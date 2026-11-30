# Flow Overview: Durable Outbox-to-Queue Envelope Transfer (C# / MySQL)

`MySqlQueueSender` transfers durable outgoing envelopes from the relational `outgoing`
outbox table to either the immediate `queue` table (`MoveFromOutgoingToQueueAsync`) or
the `scheduled` table (`MoveFromOutgoingToScheduledAsync`), and also handles direct durable
enqueue (`MoveOrWriteToQueueAsync`) and owner-fenced retry scheduling (`ScheduleRetryAsync`).

For `MoveFromOutgoingToQueueAsync`, `_moveFromOutgoingToQueueSql` runs two SQL statements:
1. `INSERT INTO <queueTable> ... SELECT ... FROM outgoing WHERE id = @id;`
2. `DELETE FROM outgoing WHERE id = @id;`
executed via `conn.CreateCommand(_moveFromOutgoingToQueueSql).ExecuteNonQueryAsync(...)`
without an explicit `BeginTransactionAsync()` / `CommitAsync()` wrapper on MySQL
(where individual statements autocommit by default).

Intended domain invariants:
- Envelope conservation: an envelope moved from `outgoing` to `queue` (or `scheduled`) must
  not remain in BOTH `outgoing` and `queue` simultaneously after failure or crash, and must
  not be lost (silent drop) or delivered twice when outbox recovery retries.
- At-most-once logical transfer of an outboxed envelope to the durable queue under
  crashes, command timeouts, and concurrent outbox recovery.
