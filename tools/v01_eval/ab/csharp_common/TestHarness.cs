using System;
using System.Collections.Generic;
using System.Text.Json;
using System.Threading.Tasks;

namespace FaroEval;

public sealed record TestCase(string Id, string BugClass, Func<Task> Run);

public static class TestHarness
{
    private sealed record CaseOutcome(string Id, string BugClass, bool Passed, string? Error);

    public static async Task<int> RunSuiteAsync(string suiteName, IReadOnlyList<TestCase> cases, int perCaseTimeoutMs = 4000)
    {
        var outcomes = new List<CaseOutcome>(cases.Count);
        int failed = 0;

        foreach (var tc in cases)
        {
            try
            {
                var task = Task.Run(tc.Run);
                var completed = await Task.WhenAny(task, Task.Delay(perCaseTimeoutMs));
                if (completed != task)
                {
                    failed++;
                    outcomes.Add(new CaseOutcome(tc.Id, tc.BugClass, false, $"TIMEOUT after {perCaseTimeoutMs}ms (possible deadlock)"));
                }
                else
                {
                    await task;
                    outcomes.Add(new CaseOutcome(tc.Id, tc.BugClass, true, null));
                }
            }
            catch (Exception ex)
            {
                failed++;
                var msg = ex.GetType().Name + ": " + ex.Message;
                if (msg.Length > 300) msg = msg[..300];
                outcomes.Add(new CaseOutcome(tc.Id, tc.BugClass, false, msg));
            }
        }

        var payload = new
        {
            suite = suiteName,
            total = outcomes.Count,
            passed = outcomes.Count - failed,
            failed,
            cases = outcomes,
        };
        Console.WriteLine(JsonSerializer.Serialize(payload));
        return failed == 0 ? 0 : 1;
    }

    public static void AssertTrue(bool condition, string message)
    {
        if (!condition) throw new InvalidOperationException(message);
    }

    public static void AssertEqual<T>(T expected, T actual, string message)
    {
        if (!EqualityComparer<T>.Default.Equals(expected, actual))
        {
            throw new InvalidOperationException($"{message} (expected={expected}, actual={actual})");
        }
    }
}
