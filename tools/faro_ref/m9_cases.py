"""Build the syntax corpus from the digest-checked inventory and source fences.

A case always exercises its own source. Cross-file peers remain separate tests,
since syntax has no catalog lookup. Supply local enclosing syntax explicitly.
"""

import re

import faro_strict_parse as strict


def contextual_files(data, spec):
    blocks = re.findall(r"^\x60{3}\w+\n(.*?)^\x60{3}$", spec, re.M | re.S)
    files = {key: block for (key, kind, *_), block in zip(data["04"], blocks, strict=True)
             if kind == "faro"}
    orders = files["orders"]
    policies = files["policies"]
    database = orders.index("[...global_database]")
    message = orders.index("[...events(")
    files["inline"] = orders[:database] + files["inline"]
    files["conditional"] = orders[:message] + files["conditional"]
    route = '  route_up: "The dead-letter operation completes without environmental failure."'
    files["dlq"] = orders[:message].replace("relaxations {", "relaxations {\n" + route) + files["dlq"]
    files["webhook"] = (orders[:orders.index("relaxations {")].replace("use std::bus::message\n", "")
                        + files["webhook"] + orders[database:message])
    files["forward"] = policies[:policies.index("pub attrs reliable_events")] + files["forward"]
    files["guard"] = policies + files["guard"]
    for key in ("ledger-ports", "dispatch", "impact"):
        files[key] = orders + files[key]
    files["diamond"] = "namespace App\n" + files["diamond"]
    files["lease"] = "namespace App::Commerce::Checkout\ncomponent inventory {\n" + files["lease"] + "}\n"
    mail = '  mail_up: "The mail service responds without environmental failure."'
    payments = files["payments"].replace("relaxations {", "relaxations {\n" + mail)
    files["notify"] = payments[:payments.rindex("}")] + files["notify"] + "}\n"
    for (key, kind, *_), block in zip(data["04"], blocks, strict=True):
        if kind == "faro" and (not block.strip() or files[key].count(block) != 1):
            raise ValueError(f"{key}: missing or repeated original fence")
    return files


def cases(data, docs):
    inherited = strict.faro_blocks(str(docs / "03-faro-v0.2-syntax-spec.md"))
    for label, block, first, last, kind, *_ in data["03"]:
        lines = inherited[block-1][2].splitlines()
        source = "\n".join(lines[first-1:last])
        if kind == "file":
            source = "namespace Inherited\n" + source + "\n"
        yield label, kind, source

    spec = (docs / "04-faro-v0.3-syntax-spec.md").read_text()
    for label, source in contextual_files(data, spec).items():
        yield label, "file", source

    for label, kind, source, _ in data["inline"]:
        yield label, kind, source
