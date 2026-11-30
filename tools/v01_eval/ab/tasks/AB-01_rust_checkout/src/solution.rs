use crate::ports::{CheckoutDeps, CheckoutError, ConfirmedOrder, SubmitOrderRequest};

pub fn submit_order<D: CheckoutDeps>(
    _deps: &D,
    _req: SubmitOrderRequest,
) -> Result<ConfirmedOrder, CheckoutError> {
    todo!("Implement submit_order per prd.md")
}
