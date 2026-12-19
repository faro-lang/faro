"""Execute only reviewed staged DDL in a disposable, socket-only PostgreSQL."""
import argparse
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile

from cases import DATA
from compare import check_gate, command, listing
from materialize import ROOT, digest, regular_bytes, require
from portable import DOCKER, checked_executable, environment, sources

TEST = "candidate::m10_tests::projections::postgres"
TABLES = {
    "inventory_holds": ("hold_id", "order_id"),
    "reconciliation_outbox": ("ticket_id", "order_id"),
    "refresh_families": ("family_id", "family_ref"),
}
# The pinned server runs as its own unprivileged user. No entrypoint-created
# temporary server, client configuration, network, host data or stored password.
SERVER = r"""
test "$(dpkg-query -W -f='${Version}' postgresql-16)" = "$1"
export PGDATA=/var/lib/postgresql/data/test
initdb --no-locale -E UTF8 --auth-local=trust --auth-host=reject >/dev/null
pg_ctl -w -o "-c listen_addresses='' -k /tmp" -l /tmp/m10.log start >/dev/null
trap 'pg_ctl -m immediate -w stop >/dev/null' EXIT
pg_isready -q -h /tmp -d postgres
psql -X -qAt -v ON_ERROR_STOP=1 -h /tmp -d postgres
"""


def render(out, run, commands):
    import sys
    sys.path.insert(0, str(ROOT / "tools/ci"))
    import check_m9
    folder = out / "sql"
    folder.mkdir()
    args = ["cargo", "test", "--offline", "--locked", "-p", "faro_engine", "--features",
            "m9-stage", "--lib", "--", TEST, "--exact"]
    env = dict(os.environ, M10_SQL=str(folder), M10_RUN=run)
    for extra, check in [(["--list"], listing), ([], check_m9.check_run)]:
        text = command(args + extra, commands, env=env, stdout=subprocess.PIPE, cwd=ROOT).decode()
        check(text, [TEST])
        (out / ("list" if extra else "execute")).write_text(text)
    names = {name + suffix for name in TABLES for suffix in (".plain", ".unique")} | {"orders.fk"}
    require({p.name for p in folder.iterdir()} == names, "SQL case set")
    result = {}
    for name in sorted(names):
        header, sql = regular_bytes(folder / name).decode().split("\n", 1)
        require(header == run and sql and "CAVEAT" not in sql and "UNKNOWN" not in sql, name)
        result[name] = sql
    return result


def script(ddl):
    def template(name):
        return regular_bytes(DATA / "sql" / (name + ".sql")).decode()

    sql = ["SELECT current_setting('server_version_num'), current_user, inet_server_addr() IS NULL;"]
    expected = ["160016|postgres|t"]

    def transaction(key, variant, columns, constraints, body, outcome):
        def quoted(values):
            return ", ".join("'" + value + "'" for value in values)
        schema = template("schema_checks").format(columns=quoted(columns),
                                                  constraints=quoted(sorted(constraints)))
        label = f"{key}.{variant}|{outcome}"
        sql.extend(["BEGIN;", ddl[key], schema, body, "ROLLBACK;", f"SELECT '{label}';"])
        expected.append(label)

    for name, (key, value) in TABLES.items():
        constraint = f"{name}_{value}_key"
        columns = [f"{name}.{col}:text:true" for col in (key, value)]
        for unique in (False, True):
            constraints = [f"{name}_pkey:PRIMARY KEY ({key})"]
            if unique:
                constraints.append(f"{constraint}:UNIQUE ({value})")
            for second in ("same", "other"):
                fails = unique and second == "same"
                state, failed, count = ("23505", constraint, 1) if fails else ("00000", "", 2)
                body = template("duplicate_check").format(table=name, key=key, value=value,
                        second=second, state=state, constraint=failed, count=count)
                transaction(name + (".unique" if unique else ".plain"), second, columns,
                            constraints, body, f"{state}|{failed}|{count}")
    for hold, state, failed, count in (("held", "00000", "", 1), ("missing", "23503", "orders_hold_id_fkey", 0)):
        body = template("foreign_key_check").format(hold=hold, state=state, constraint=failed, count=count)
        transaction("orders.fk", hold, ["inventory_holds.hold_id:text:true", "orders.order_id:uuid:true",
                    "orders.hold_id:text:true"], ["inventory_holds_pkey:PRIMARY KEY (hold_id)",
                    "orders_hold_id_fkey:FOREIGN KEY (hold_id) REFERENCES inventory_holds(hold_id)",
                    "orders_pkey:PRIMARY KEY (order_id)"], body, f"{state}|{failed}|{count}")
    return ("\n".join(sql) + "\n").encode(), expected


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--due", action="store_true", required=True)
    parser.add_argument("--require-pinned", action="store_true", required=True)
    parser.parse_args()
    out = Path(tempfile.mkdtemp(prefix="m10-postgres-")).resolve()
    print("M10 PostgreSQL evidence", out, flush=True)
    run = secrets.token_hex(16)
    docker = checked_executable("docker", DOCKER)
    commands = []
    with environment() as pins:
        sources()
        os.environ.setdefault("CARGO_TARGET_DIR", str(ROOT / ".m9/m10/target"))
        ddl = render(out, run, commands)
        data, expected = script(ddl)
        sources()
    (out / "stdin.sql").write_bytes(data)
    image = pins["postgres"]
    require(image.startswith("postgres@sha256:") and len(image.split(":")[1]) == 64, "image digest")
    args = [docker, "run", "--platform", "linux/amd64", "--rm", "-i", "--network", "none", "--pull", "never",
            "--tmpfs", "/var/lib/postgresql/data:rw,mode=1777", "--user", "postgres",
            "--entrypoint", "/bin/bash", image, "-ceu", SERVER, "m10", pins["postgres_version"]]
    result = command(args, commands, input=data, stdout=subprocess.PIPE)
    (out / "stdout").write_bytes(result)
    require(result == ("\n".join(expected) + "\n").encode(), "SQL results")
    report = dict(run=run, commands=commands, ddl={k: digest(v.encode()) for k, v in ddl.items()},
                  results=expected, cases=["contract.432", "contract.434"])
    check_gate("postgres", report["cases"])
    (out / "postgres.json").write_text(json.dumps(report, sort_keys=True))
    print("Verified 14 rollback transactions")


if __name__ == "__main__":
    main()
