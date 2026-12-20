//! Effects execution comparisons, one isolated root per contract group.
mod accounting;
mod bounds;
mod corruptions;
mod fields;
mod fixtures;
mod legacy;
mod records;

#[test]
fn effects() {
    fixtures::run("effects");
}

#[test]
fn consent() {
    fixtures::run("consent");
}

#[test]
fn retries() {
    fixtures::run("retries");
}

#[test]
fn obligations() {
    fixtures::run("obligations");
}

#[test]
fn sources() {
    fixtures::run("sources");
}

#[test]
fn transport() {
    transport::examples();
    fixtures::run("transport");
}

#[test]
fn fields() {
    fixtures::run("fields");
}

#[test]
fn bounds() {
    bounds::policy_and_runtime();
    fixtures::run("bounds");
}
mod consent;
mod effects;
mod obligations;
mod retries;
mod sources;
mod transport;
