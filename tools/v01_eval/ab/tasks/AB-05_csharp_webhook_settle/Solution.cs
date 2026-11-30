using System;
using System.Threading.Tasks;

namespace Ab05WebhookSettle;

public static class SettlementWorker
{
    public static Task<WebhookError> HandleWebhookAsync(ISettlementWebhookDeps deps, SettlementPayload payload)
    {
        throw new NotImplementedException("Implement HandleWebhookAsync per prd.md");
    }
}
