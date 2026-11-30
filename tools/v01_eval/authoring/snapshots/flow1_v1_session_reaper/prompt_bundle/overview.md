# Flow Overview: Chat Session Warmup & Idle Eviction (Rust)

This service manages warm in-memory `AgentActor` sessions backed by a durable SQLite
`ChatSessionCatalogService` and an in-memory `ActorRegistry` + `WorkspaceLiveIndex`.

Two flows operate concurrently on the same `session_id`:
1. `ensure_warm_session(session_id)`: Ensures a session actor is warm, configured,
   workspace-bound, hydrated from the SQLite catalog, and indexed in `WorkspaceLiveIndex`
   before serving user prompts.
2. `reap_idle_sessions_with_timeout(timeout_minutes)` -> `soft_stop_agent(agent_id)`:
   Periodically evicts warm sessions that have no pending tool permission, are not busy
   serving a turn, and have exceeded `idle_timeout_minutes`.

Intended domain invariants:
- No busy session (currently running a turn or holding a pending tool permission) is evicted.
- No prompt caller observes a warm session as ready before configuration and hydration complete.
- Failed warmup cleans up both `ActorRegistry` and `WorkspaceLiveIndex` without leaking orphaned warm resources.
