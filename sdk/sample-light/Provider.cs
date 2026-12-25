// SPDX-License-Identifier: MIT
// Copyright (c) 2026 matiserv and NGineHub contributors. See sdk/LICENSE.

// Sample Light: wirtualna podkładka. Ten program nie otwiera żadnych urządzeń.
using System;
using System.IO;
using System.Text;
using System.Web.Script.Serialization;
using Fields = System.Collections.Generic.Dictionary<string, object>;

internal sealed class Provider
{
    private const int MaxBytes = 64 * 1024;
    private const int LedCount = 8;
    private static readonly UTF8Encoding Utf8 = new UTF8Encoding(false, true);
    private static readonly JavaScriptSerializer Json = new JavaScriptSerializer
    {
        MaxJsonLength = MaxBytes,
        RecursionLimit = 12
    };

    // Ustawienia lokalne pozostają niezależne od ostatniej klatki z huba.
    private bool power = true;
    private int brightness = 75;
    private int tests;
    private string frame;

    private static object Error(string message)
    {
        return new { ok = false, error = message };
    }

    private static string[] Labels(string language)
    {
        switch (language)
        {
            case "pl": return new[] { "Zasilanie", "Jasność", "Test", "Stan", "Online" };
            case "de": return new[] { "Strom", "Helligkeit", "Test", "Status", "Online" };
            case "fr": return new[] { "Alimentation", "Luminosité", "Test", "État", "En ligne" };
            default:   return new[] { "Power", "Brightness", "Test", "State", "Online" };
        }
    }

    private object Scan(string language)
    {
        var labels = Labels(language);
        string status = frame ?? labels[4];
        if (tests != 0) status += " · " + labels[2] + " " + tests;
        var controls = new object[]
        {
            new { id = "power", label = labels[0], type = "toggle", value = power },
            new { id = "brightness", label = labels[1], type = "slider", min = 0, max = 100, value = brightness },
            new { id = "test", label = labels[2], type = "button" },
            new { id = "state", label = labels[3], type = "text", value = status }
        };
        var pad = new { id = "pad1", kind = "mousepad", name = "Example Pad", leds = LedCount, controls };
        return new { ok = true, devices = new[] { pad } };
    }

    private object Set(string control, object value)
    {
        switch (control)
        {
            case "power":
                if (!(value is bool)) return Error("power expects a boolean");
                power = (bool)value;
                break;
            case "brightness":
                if (!(value is int) || (int)value < 0 || (int)value > 100)
                    return Error("brightness expects an integer from 0 to 100");
                brightness = (int)value;
                break;
            case "test":
                if (value != null) return Error("test expects null");
                tests++;
                break;
            default:
                return Error("Unknown or read-only control");
        }
        return new { ok = true };
    }

    private object Rgb(object[] colors)
    {
        if (colors == null || (colors.Length != 0 && colors.Length != LedCount))
            return Error("Expected eight RGB triples or an empty array");

        // Zweryfikuj całą klatkę przed zmianą stanu. W realnej integracji dopiero
        // po tej pętli wyślij dane do urządzenia lub przywróć ustawienia lokalne.
        var pixels = new string[colors.Length];
        for (int i = 0; i < colors.Length; i++)
        {
            var rgb = colors[i] as object[];
            if (rgb == null || rgb.Length != 3) return Error("Expected an RGB triple");
            foreach (object channel in rgb)
                if (!(channel is int) || (int)channel < 0 || (int)channel > 255)
                    return Error("Expected an integer channel from 0 to 255");

            pixels[i] = string.Format("#{0:X2}{1:X2}{2:X2}", rgb[0], rgb[1], rgb[2]);
        }
        frame = pixels.Length == 0 ? null : string.Join(" ", pixels);
        return new { ok = true };
    }

    private object Handle(Fields request)
    {
        object op, api, language, device, control, value, colors;
        if (request == null || !request.TryGetValue("op", out op))
            return Error("Missing operation");
        if (op as string == "scan")
        {
            if (!request.TryGetValue("api", out api) || !object.Equals(api, 1))
                return Error("Unsupported API");
            if (!request.TryGetValue("language", out language) || !(language is string))
                return Error("Missing language");
            return Scan((string)language);
        }
        if (!request.TryGetValue("device", out device) || device as string != "pad1")
            return Error("Unknown device");
        if (op as string == "set" && request.TryGetValue("control", out control)
            && request.TryGetValue("value", out value))
            return Set(control as string, value);
        if (op as string == "rgb" && request.TryGetValue("colors", out colors))
            return Rgb(colors as object[]);
        return Error("Invalid operation");
    }

    private object Parse(byte[] buffer, int length)
    {
        if (length > MaxBytes) return Error("Request too long");
        try
        {
            string line = Utf8.GetString(buffer, 0, length);
            return Handle(Json.DeserializeObject(line) as Fields);
        }
        catch (ArgumentException) { return Error("Invalid JSON or UTF-8"); }
        catch (InvalidOperationException) { return Error("Invalid JSON"); }
    }

    private static void Main()
    {
        var provider = new Provider();
        var buffer = new byte[MaxBytes];
        int length = 0;
        using (var input = new BufferedStream(Console.OpenStandardInput()))
        using (var output = new StreamWriter(Console.OpenStandardOutput(), Utf8))
        {
            output.NewLine = "\n";
            output.AutoFlush = true;
            int next;
            while ((next = input.ReadByte()) != -1)
            {
                if (next == '\n')
                {
                    output.WriteLine(Json.Serialize(provider.Parse(buffer, length)));
                    length = 0;
                }
                else if (length < MaxBytes)
                {
                    buffer[length++] = (byte)next;
                }
                else
                {
                    // Odrzuć nadmiar aż do LF, aby kolejne polecenie trafiło do nowego bufora.
                    length = MaxBytes + 1;
                }
            }
        }
    }
}
