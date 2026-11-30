using System;
using System.Threading.Tasks;

namespace Ab06Checkout;

public static class CheckoutCoordinator
{
    public static Task<PortResult<ConfirmedOrder>> SubmitOrderAsync(ICheckoutDeps deps, SubmitOrderRequest req)
    {
        throw new NotImplementedException("Implement SubmitOrderAsync per prd.md");
    }
}
