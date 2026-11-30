using System;
using System.Threading.Tasks;

namespace Ab04Refund;

public static class Program
{
    public static async Task<int> Main(string[] args)
    {
        var mode = args.Length > 0 ? args[0] : "smoke";
        if (mode == "smoke")
        {
            return await SmokeTests.RunAsync();
        }
#if INCLUDE_HELD_OUT
        if (mode == "held_out")
        {
            return await FaultTests.RunAsync();
        }
#endif
        Console.Error.WriteLine($"Unknown mode: {mode}");
        return 2;
    }
}
