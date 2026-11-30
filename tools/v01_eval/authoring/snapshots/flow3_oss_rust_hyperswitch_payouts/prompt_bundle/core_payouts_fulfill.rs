#[instrument(skip_all)]
pub async fn payouts_fulfill_core(
    state: SessionState,
    platform: domain::Platform,
    header_payload: HeaderPayload,
    req: payouts::PayoutActionRequest,
) -> RouterResponse<payouts::PayoutCreateResponse> {
    let mut payout_data = Box::pin(make_payout_data(
        &state,
        &platform,
        None,
        &payouts::PayoutRequest::PayoutActionRequest(req.to_owned()),
        &state.locale,
    ))
    .await?;

    let payout_attempt = payout_data.payout_attempt.to_owned();
    let status = payout_attempt.status;
    let dimensions = dimension_state::Dimensions::new()
        .with_processor_merchant_id(platform.get_processor().get_processor_merchant_id())
        .with_provider_merchant_id(platform.get_provider().get_provider_merchant_id());

    // Verify if fulfillment can be triggered
    if helpers::is_payout_terminal_state(status)
        || status != api_enums::PayoutStatus::RequiresFulfillment
    {
        return Err(report!(errors::ApiErrorResponse::InvalidRequestData {
            message: format!(
                "Payout {:?} cannot be fulfilled for status {}",
                payout_attempt.payout_id, status
            ),
        }));
    }

    // Form connector data
    let connector_data = match &payout_attempt.connector {
        Some(connector) => api::ConnectorData::get_payout_connector_by_name(
            &state.conf.connectors,
            connector,
            api::GetToken::Connector,
            payout_attempt.merchant_connector_id.clone(),
        )
        .change_context(errors::ApiErrorResponse::InternalServerError)
        .attach_printable("Failed to get the connector data")?,
        _ => Err(errors::ApplicationError::InvalidConfigurationValueError(
            "Connector not found in payout_attempt - should not reach here.".to_string(),
        ))
        .change_context(errors::ApiErrorResponse::MissingRequiredField {
            field_name: "connector".into(),
        })
        .attach_printable("Connector not found for payout fulfillment")?,
    };

    Box::pin(helpers::fetch_payout_method_data(
        &state,
        &mut payout_data,
        &connector_data,
        &platform,
    ))
    .await?;

    // Fetch source_bank_data if not present
    if payout_data.source_bank_data.is_none() {
        payout_data.source_bank_data = helpers::SourceBankDataOperation::get_temp_source_bank_data(
            &state,
            payout_data.payout_attempt.source_bank_data_token.clone(),
            payout_data.customer_details.as_ref().map(|customer| {
                #[cfg(feature = "v1")]
                {
                    customer.get_id().clone()
                }
                #[cfg(not(feature = "v1"))]
                {
                    customer.id.clone()
                }
            }),
            platform.get_processor().get_key_store(),
        )
        .await?;
    }

    Box::pin(fulfill_payout(
        &state,
        &platform,
        header_payload,
        &connector_data,
        &mut payout_data,
        &dimensions,
    ))
    .await
    .attach_printable("Payout fulfillment failed for given Payout request")?;

    trigger_webhook_and_handle_response(&state, &platform, &payout_data).await
}
pub async fn fulfill_payout(
    state: &SessionState,
    platform: &domain::Platform,
    header_payload: HeaderPayload,
    connector_data: &api::ConnectorData,
    payout_data: &mut PayoutData,
    dimensions: &dimension_state::DimensionsWithProcessorAndProviderMerchantId,
) -> RouterResult<()> {
    // 1. Form Router data
    let mut router_data =
        core_utils::construct_payout_router_data(state, connector_data, platform, payout_data)
            .await?;

    let (gateway_context, updated_state) = decide_unified_connector_service_payout(
        state,
        platform,
        header_payload,
        &router_data,
        connector_data,
        payout_data,
    )
    .await?;

    // 2. Get/Create access token
    access_token::create_access_token(
        &updated_state,
        connector_data,
        platform,
        &mut router_data,
        payout_data.payouts.payout_type.to_owned(),
        &gateway_context,
    )
    .await?;

    // 3. Call connector service
    let db = &*state.store;
    let dimension_with_connector = dimensions.with_connector(connector_data.connector_name);
    let router_data_resp = match helpers::should_continue_payout(&router_data) {
        true => {
            // Proxy tokens are request-scoped, so do not schedule normal sync.
            if payout_data.payout_attempt.execution_kind == api_enums::PayoutExecutionKind::Normal {
                payout_sync::PayoutSyncWorkFlow::add_payout_sync_task_to_process_tracker(
                    &updated_state,
                    payout_data,
                    updated_state.conf.application_source,
                    &dimension_with_connector,
                )
                .await
                .change_context(errors::ApiErrorResponse::InternalServerError)
                .attach_printable("Failed to add payout sync task to process tracker")?;
            }

            let connector_integration: services::BoxedPayoutConnectorIntegrationInterface<
                api::PoFulfill,
                types::PayoutsData,
                types::PayoutsResponseData,
            > = connector_data.connector.get_connector_integration();

            payout_gateway::execute_payout_gateway(
                &updated_state,
                connector_integration,
                &router_data,
                payments::CallConnectorAction::Trigger,
                None,
                None,
                gateway_context.clone(),
            )
            .await
            .to_payout_failed_response()?
        }
        false => router_data,
    };

    // 4. Process data returned by the connector
    match router_data_resp.response {
        Ok(payout_response_data) => {
            let status = payout_response_data
                .status
                .unwrap_or(payout_data.payout_attempt.status.to_owned());
            payout_data.payouts.status = status;
            let updated_payout_attempt = storage::PayoutAttemptUpdate::StatusUpdate {
                connector_eligibility_reference_id: None,
                connector_payout_id: payout_response_data.connector_payout_id,
                status,
                error_code: payout_response_data.error_code,
                error_message: payout_response_data.error_message,
                is_eligible: payout_response_data.payout_eligible,
                unified_code: None,
                unified_message: None,
                payout_connector_metadata: payout_response_data.payout_connector_metadata,
                active_frm_id: None,
            };
            payout_data.payout_attempt = db
                .update_payout_attempt(
                    &payout_data.payout_attempt,
                    updated_payout_attempt,
                    &payout_data.payouts,
                    platform.get_processor().get_account().storage_scheme,
                )
                .await
                .change_context(errors::ApiErrorResponse::InternalServerError)
                .attach_printable("Error updating payout_attempt in db")?;
            payout_data.payouts = db
                .update_payout(
                    &payout_data.payouts,
                    storage::PayoutsUpdate::StatusUpdate { status },
                    &payout_data.payout_attempt,
                    platform.get_processor().get_account().storage_scheme,
                )
                .await
                .change_context(errors::ApiErrorResponse::InternalServerError)
                .attach_printable("Error updating payouts in db")?;
            if payout_data.payouts.recurring
                && payout_data.payouts.payout_method_id.clone().is_none()
            {
                let payout_method_data = payout_data
                    .payout_method_data
                    .clone()
                    .get_required_value("payout_method_data")?;

                if let Some(customer_id) = payout_data.payouts.customer_id.clone() {
                    helpers::save_payout_data_to_locker(
                        &updated_state,
                        payout_data,
                        &customer_id,
                        &payout_method_data,
                        None,
                        platform,
                    )
                    .await
                    .attach_printable("Failed to save payout data to locker")?;
                }
            }
        }
        Err(err) => {
            // Only explicit client errors establish that the payout failed. Keep all other
            // outcomes pending so the payout sync workflow can reconcile the final status.
            let status = match err.status_code {
                400..=499 => storage_enums::PayoutStatus::Failed,
                _ => storage_enums::PayoutStatus::Pending,
            };
            let (error_code, error_message) = (Some(err.code), Some(err.message));
            let (unified_code, unified_message) = helpers::get_gsm_record(
                &updated_state,
                error_code.clone(),
                error_message.clone(),
                payout_data.payout_attempt.connector.clone(),
                consts::PAYOUT_FLOW_STR,
                crate::consts::DEFAULT_SUBFLOW_STR,
            )
            .await
            .map_or(
                (
                    Some(crate::consts::DEFAULT_UNIFIED_ERROR_CODE.to_string()),
                    Some(crate::consts::DEFAULT_UNIFIED_ERROR_MESSAGE.to_string()),
                ),
                |gsm| (gsm.unified_code, gsm.unified_message),
            );
            let updated_payout_attempt = storage::PayoutAttemptUpdate::StatusUpdate {
                connector_eligibility_reference_id: None,
                connector_payout_id: payout_data.payout_attempt.connector_payout_id.to_owned(),
                status,
                error_code,
                error_message,
                is_eligible: None,
                unified_code: unified_code
                    .map(UnifiedCode::try_from)
                    .transpose()
                    .change_context(errors::ApiErrorResponse::InvalidDataValue {
                        field_name: "unified_code".into(),
                    })?,
                unified_message: unified_message
                    .map(UnifiedMessage::try_from)
                    .transpose()
                    .change_context(errors::ApiErrorResponse::InvalidDataValue {
                        field_name: "unified_message".into(),
                    })?,
                payout_connector_metadata: payout_data
                    .payout_attempt
                    .payout_connector_metadata
                    .to_owned(),
                active_frm_id: None,
            };
            payout_data.payout_attempt = db
                .update_payout_attempt(
                    &payout_data.payout_attempt,
                    updated_payout_attempt,
                    &payout_data.payouts,
                    platform.get_processor().get_account().storage_scheme,
                )
                .await
                .change_context(errors::ApiErrorResponse::InternalServerError)
                .attach_printable("Error updating payout_attempt in db")?;
            payout_data.payouts = db
                .update_payout(
                    &payout_data.payouts,
                    storage::PayoutsUpdate::StatusUpdate { status },
                    &payout_data.payout_attempt,
                    platform.get_processor().get_account().storage_scheme,
                )
                .await
                .change_context(errors::ApiErrorResponse::InternalServerError)
                .attach_printable("Error updating payouts in db")?;
        }
    };

    Ok(())
}
