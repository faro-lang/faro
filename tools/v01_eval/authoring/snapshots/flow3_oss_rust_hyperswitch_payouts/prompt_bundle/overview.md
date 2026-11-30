# Flow Overview: Payment Router Payout Fulfillment (Rust)

The HTTP route `payouts_fulfill` (alongside `payouts_cancel`) invokes `api::server_wrap`
with `api_locking::LockAction::NotApplicable` and delegates to `payouts_fulfill_core`:
1. Loads `payout_data` (`payout_attempt` + `payouts`) from the database.
2. Checks `status == PayoutStatus::RequiresFulfillment` (rejecting terminal or other states).
3. Resolves connector metadata, payout method data, and optional source bank data.
4. Calls `fulfill_payout`:
   - Constructs connector router data and creates an access token.
   - Schedules a `PayoutSyncWorkFlow` sync task on the process tracker (for `Normal` kind).
   - Executes the external payment connector disbursement (`payout_gateway::execute_payout_gateway`).
   - Updates `payout_attempt` and `payouts` status in the database (marking `Failed` on 4xx,
     `Pending` on 5xx/timeout, or the connector-returned status on `Ok`).
5. Triggers outbound merchant webhook and returns HTTP JSON response.

Intended domain invariants:
- At-most-once payout disbursement: for a given `payout_id`, external `execute_payout_gateway`
  must be invoked at most once across concurrent fulfillment requests.
- Status transition soundness: fulfillment only runs from `RequiresFulfillment` and never
  leaves an unrecorded external disbursement without reconciliation/sync tracking.
