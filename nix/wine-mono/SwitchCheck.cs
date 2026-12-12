// Compile with the Wine Mono mcs.exe -platform:x64, then run in a disposable prefix.
using System;
using System.Reflection.Emit;

public static class SwitchCheck
{
    // Emit switch directly. A C# compiler can insert a width conversion first.
    static Func<T, int> MakeSwitch<T>()
    {
        var method = new DynamicMethod("Dispatch", typeof(int), new[] { typeof(T) });
        var il = method.GetILGenerator();
        var labels = new[] { il.DefineLabel(), il.DefineLabel(), il.DefineLabel() };
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Switch, labels);
        il.Emit(OpCodes.Ldc_I4_M1);
        il.Emit(OpCodes.Ret);
        for (int i = 0; i < labels.Length; ++i)
        {
            il.MarkLabel(labels[i]);
            il.Emit(OpCodes.Ldc_I4, i + 4);
            il.Emit(OpCodes.Ret);
        }
        return (Func<T, int>)method.CreateDelegate(typeof(Func<T, int>));
    }

    static void Check(long value, int actual)
    {
        int expected = value >= 0 && value <= 2 ? (int)value + 4 : -1;
        if (actual != expected)
            throw new Exception($"Switch({value}) returned {actual}, expected {expected}");
    }

    public static void Main()
    {
        if (IntPtr.Size != 8)
            throw new Exception("Run with the AMD64 runtime");
        int[] common = { -1, 0, 1, 2, 3, 2000, int.MinValue, int.MaxValue };
        const long high = 1L << 32;
        long[] wide = { high, high + 1, high + 2, 2 - high, long.MinValue, long.MaxValue };
        var narrowSwitch = MakeSwitch<int>();
        foreach (int i in common)
            Check(i, narrowSwitch(i));
        var wideSwitch = MakeSwitch<long>();
        foreach (int i in common)
            Check(i, wideSwitch(i));
        foreach (long i in wide)
            Check(i, wideSwitch(i));
        Console.WriteLine("All 22 switch cases passed");
    }
}
