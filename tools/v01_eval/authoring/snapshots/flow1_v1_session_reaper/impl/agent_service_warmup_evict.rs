    pub async fn ensure_warm_session(session_id: &AgentId) -> Result<(), AgentServiceError> {
        if ActorRegistry::global()
            .get::<crate::actors::agent::AgentActor, _>(session_id)
            .is_some()
        {
            return Ok(());
        }

        let session = match crate::api::ChatSessionCatalogService::get(&session_id.0).await {
            Ok(session) => session,
            Err(CoreError::NotFound { .. }) => {
                return Err(AgentServiceError::AgentNotFound(session_id.clone()));
            }
            Err(error) => return Err(AgentServiceError::from_core_error(error)),
        };

        let workspace = crate::api::WorkspaceCatalogService::get(&session.workspace_id)
            .await
            .map_err(AgentServiceError::from_core_error)?;

        let canonical_root = crate::agent_tools::common::session_fs::canonicalize_root(
            std::path::Path::new(&workspace.root_directory),
        )
        .map_err(|error| AgentServiceError::InvalidRequest(error.to_string()))?;
        let root_path = canonical_root.to_string_lossy().into_owned();

        // Concurrent cold prompts can race create; the loser joins the winner.
        match Self::create_agent_with_id(session_id.clone()).await {
            Ok(_) => {}
            Err(AgentServiceError::AgentExecution(message))
                if message.contains("already exists") =>
            {
                if Self::wait_for_peer_warmup(session_id).await? {
                    let _ = crate::api::ChatSessionCatalogService::touch_activity(&session_id.0)
                        .await;
                    return Ok(());
                }
                // Winner failed/cleaned up — retry create once.
                Self::create_agent_with_id(session_id.clone()).await?;
            }
            Err(error) => return Err(error),
        }

        if let Err(error) = Self::configure_agent_assuming_warm(
            session_id,
            session.agent_configuration_id.clone(),
        )
        .await
        {
            let _ = Self::soft_stop_agent(session_id).await;
            return Err(error);
        }

        let addr = match ActorRegistry::global()
            .get::<crate::actors::agent::AgentActor, _>(session_id)
        {
            Some(addr) => addr,
            None => {
                let _ = Self::soft_stop_agent(session_id).await;
                return Err(AgentServiceError::AgentNotFound(session_id.clone()));
            }
        };

        if let Err(error) = addr
            .send(crate::actors::agent::BindWorkspace {
                workspace_id: workspace.workspace_id.clone(),
            })
            .await
            .map_err(|error| AgentServiceError::MessageDelivery(error.to_string()))
            .and_then(|inner| inner)
        {
            let _ = Self::soft_stop_agent(session_id).await;
            return Err(error);
        }

        if let Err(error) =
            Self::set_session_root_directory_assuming_warm(session_id, root_path).await
        {
            let _ = Self::soft_stop_agent(session_id).await;
            return Err(error);
        }

        if let Err(error) = addr
            .send(crate::actors::agent::HydrateFromCatalog)
            .await
            .map_err(|error| AgentServiceError::MessageDelivery(error.to_string()))
            .and_then(|inner| inner)
        {
            let _ = Self::soft_stop_agent(session_id).await;
            return Err(error);
        }

        if let Err(error) =
            crate::api::WorkspaceLiveIndex::insert(&workspace.workspace_id, session_id)
        {
            let _ = Self::soft_stop_agent(session_id).await;
            return Err(AgentServiceError::from_core_error(error));
        }

        // Reset idle clock so the reaper cannot immediately soft-stop a freshly warmed actor.
        if let Err(error) = crate::api::ChatSessionCatalogService::touch_activity(&session_id.0).await
        {
            let _ = Self::soft_stop_agent(session_id).await;
            return Err(AgentServiceError::from_core_error(error));
        }

        Ok(())
    }

    /// Wait for a concurrent [`ensure_warm_session`] winner to finish live-index insert.
    async fn wait_for_peer_warmup(session_id: &AgentId) -> Result<bool, AgentServiceError> {
        for _ in 0..100 {
            match crate::api::WorkspaceLiveIndex::contains_agent(session_id) {
                Ok(true) => return Ok(true),
                Ok(false) => {
                    if ActorRegistry::global()
                        .get::<crate::actors::agent::AgentActor, _>(session_id)
                        .is_none()
                    {
                        // Winner aborted — caller may retry create.
                        return Ok(false);
                    }
                }
                Err(error) => return Err(AgentServiceError::from_core_error(error)),
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        // Timed out waiting; treat as warm if the actor is still registered.
        Ok(ActorRegistry::global()
            .get::<crate::actors::agent::AgentActor, _>(session_id)
            .is_some())
    }

    /// Stop the live actor and remove it from the registry / live index.
    /// Keeps durable `chat_sessions` / `chat_messages` rows.
    pub async fn soft_stop_agent(agent_id: &AgentId) -> Result<(), AgentServiceError> {
        Self::soft_stop_agent_with_context(agent_id, None).await
    }

    pub async fn soft_stop_agent_with_context(
        agent_id: &AgentId,
        correlation_id: Option<&str>,
    ) -> Result<(), AgentServiceError> {
        let started = Instant::now();
        tracing::info!(
            event_name = "core.agent.soft_stopped",
            operation = "soft_stop_agent",
            agent_id = %agent_id.0,
            correlation_id,
            outcome = "started"
        );

        let maybe_addr =
            ActorRegistry::global().get::<crate::actors::agent::AgentActor, _>(agent_id);

        if let Some(addr) = maybe_addr {
            let shutdown_result = addr.send(StopAgent).await;
            ActorRegistry::global().remove::<crate::actors::agent::AgentActor, _>(agent_id);
            crate::api::WorkspaceLiveIndex::remove_agent(agent_id).map_err(
                AgentServiceError::from_core_error,
            )?;

            if let Err(error) = Self::handle_shutdown_result(
                shutdown_result,
                agent_id,
                correlation_id,
                started,
                "soft_stop_agent",
            ) {
                return Err(error);
            }
        } else {
            crate::api::WorkspaceLiveIndex::remove_agent(agent_id).map_err(
                AgentServiceError::from_core_error,
            )?;
        }

        tracing::info!(
            event_name = "core.agent.soft_stopped",
            operation = "soft_stop_agent",
            agent_id = %agent_id.0,
            correlation_id,
            duration_ms = started.elapsed().as_millis() as u64,
            outcome = "success"
        );
        Ok(())
    }

