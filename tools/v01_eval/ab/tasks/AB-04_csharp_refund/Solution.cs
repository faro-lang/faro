using System;
using System.Threading.Tasks;

namespace Ab04Refund;

public static class RefundCoordinator
{
    public static Task<PortResult<OrderRow>> RefundOrderAsync(IRefundDeps deps, RefundOrderRequest req)
    {
        throw new NotImplementedException("Implement RefundOrderAsync per prd.md");
    }
}
