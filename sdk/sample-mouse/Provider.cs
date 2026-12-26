// SPDX-License-Identifier: MIT
// Copyright (c) 2026 matiserv and NGineHub contributors. See sdk/LICENSE.

// Sample Mouse: wirtualna mysz dla SDK v2. Ma ustawienia, profile, baterię,
// dwie diody i własny rysunek. Ten program nie otwiera żadnych urządzeń.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Web.Script.Serialization;
using Fields = System.Collections.Generic.Dictionary<string, object>;

internal sealed class Provider
{
    private const int MaxBytes = 64 * 1024;
    private const int LedCount = 2;
    private static readonly UTF8Encoding Utf8 = new UTF8Encoding(false, true);
    private static readonly JavaScriptSerializer Json = new JavaScriptSerializer
    {
        MaxJsonLength = MaxBytes,
        RecursionLimit = 12
    };

    // W prawdziwej integracji te wartości trzyma pamięć urządzenia.
    private sealed class Profile
    {
        public int Dpi = 800;
        public int PollingRate = 1000;
        public int Forward = 5;
        public int Back = 4;
        public bool AngleSnapping;
        public object[] Logo = { 0, 120, 255 };
    }

    private readonly Profile[] profiles = { new Profile(), new Profile { Dpi = 1600 } };
    private int active;
    private string language = "en";

    private Profile Current { get { return profiles[active]; } }

    private static object Error(string message)
    {
        return new { ok = false, error = message };
    }

    private string Say(string en, string pl, string de, string fr)
    {
        switch (language)
        {
            case "pl": return pl;
            case "de": return de;
            case "fr": return fr;
            default: return en;
        }
    }

    private object Scan()
    {
        var lights = new object[]
        {
            new { x = 0.5, y = 0.22, zone = "wheel" },
            new { x = 0.5, y = 0.76, zone = "logo" }
        };
        var mouse = new
        {
            id = "mouse1", kind = "mouse", name = "Example Mouse",
            leds = LedCount, lights, settings = true, battery = true
        };
        return new { ok = true, devices = new[] { mouse } };
    }

    private static object Battery()
    {
        return new { percent = 72, charging = false };
    }

    private object Read()
    {
        var actions = new object[]
        {
            new { value = 0, label = Say("Off", "Wyłączony", "Aus", "Désactivé") },
            new { value = 1, label = Say("Left click", "Lewy klik", "Linksklick", "Clic gauche") },
            new { value = 4, label = Say("Back", "Wstecz", "Zurück", "Précédent") },
            new { value = 5, label = Say("Forward", "Dalej", "Vorwärts", "Suivant") }
        };
        var rates = new[] { 125, 500, 1000 }
            .Select(rate => new { value = rate, label = rate + " Hz" }).ToArray();
        var settings = new object[]
        {
            new { setting = "dpi_stage:1", type = "range", value = Current.Dpi,
                  min = 100, max = 26000, step = 100, unit = "dpi" },
            new { setting = "angle_snapping", type = "toggle", value = Current.AngleSnapping },
            new { setting = "polling_rate", type = "choice", value = Current.PollingRate, options = rates },
            new { setting = "button:forward", type = "choice", value = Current.Forward, options = "actions" },
            new { setting = "button:back", type = "choice", value = Current.Back, options = "actions" },
            new { setting = "zone_colour:logo", type = "colour", value = Current.Logo }
        };
        return new
        {
            ok = true,
            storage = "device",
            origin = "device",
            battery = Battery(),
            profiles = new { active = active + 1, count = profiles.Length },
            factory_reset = true,
            lists = new { actions },
            settings
        };
    }

    // Hub przysyła tylko zmienione ustawienia i porównuje odpowiedź z prośbą.
    // Najpierw sprawdź wszystkie wartości, a dopiero potem zmień urządzenie.
    private object Write(object[] changes)
    {
        if (changes == null) return Error("Expected a list of changes");
        var apply = new List<Action>();
        foreach (Fields change in changes.OfType<Fields>())
        {
            object setting, value;
            if (!change.TryGetValue("setting", out setting) || !change.TryGetValue("value", out value))
                return Error("Expected setting and value");
            int number = value is int ? (int)value : -1;
            var colour = value as object[];
            string name = setting as string;
            if (name == "dpi_stage:1" && number >= 100 && number <= 26000 && number % 100 == 0)
                apply.Add(() => Current.Dpi = number);
            else if (name == "polling_rate" && (number == 125 || number == 500 || number == 1000))
                apply.Add(() => Current.PollingRate = number);
            else if (name == "button:forward" && new[] { 0, 1, 4, 5 }.Contains(number))
                apply.Add(() => Current.Forward = number);
            else if (name == "button:back" && new[] { 0, 1, 4, 5 }.Contains(number))
                apply.Add(() => Current.Back = number);
            else if (name == "angle_snapping" && value is bool)
                apply.Add(() => Current.AngleSnapping = (bool)value);
            else if (name == "zone_colour:logo" && IsColour(colour))
                apply.Add(() => Current.Logo = colour);
            else
                return Error("Unsupported setting or value");
        }
        if (apply.Count != changes.Length) return Error("Expected objects");
        apply.ForEach(change => change());
        return Read();
    }

    private static bool IsColour(object[] rgb)
    {
        return rgb != null && rgb.Length == 3
            && rgb.All(channel => channel is int && (int)channel >= 0 && (int)channel <= 255);
    }

    private object Handle(Fields request)
    {
        object op, api, value;
        if (request == null || !request.TryGetValue("op", out op)) return Error("Missing operation");
        if (op as string == "scan")
        {
            if (!request.TryGetValue("api", out api) || !object.Equals(api, 2))
                return Error("Unsupported API");
            request.TryGetValue("language", out value);
            language = value as string ?? "en";
            return Scan();
        }
        if (!request.TryGetValue("device", out value) || value as string != "mouse1")
            return Error("Unknown device");
        switch (op as string)
        {
            case "read":
                return Read();
            case "battery":
                return new { ok = true, battery = Battery() };
            case "write":
                request.TryGetValue("changes", out value);
                return Write(value as object[]);
            case "profile":
                request.TryGetValue("number", out value);
                if (!(value is int) || (int)value < 1 || (int)value > profiles.Length)
                    return Error("Unknown profile");
                active = (int)value - 1;
                return Read();
            case "factory":
                profiles[active] = new Profile();
                return Read();
            case "rgb":
                request.TryGetValue("colors", out value);
                var colors = value as object[];
                bool valid = colors != null && (colors.Length == 0 || colors.Length == LedCount)
                    && colors.All(rgb => IsColour(rgb as object[]));
                return valid ? new { ok = true } : Error("Expected two RGB triples or an empty array");
            default:
                return Error("Invalid operation");
        }
    }

    private object Parse(string line)
    {
        if (Utf8.GetByteCount(line) > MaxBytes) return Error("Request too long");
        try { return Handle(Json.DeserializeObject(line) as Fields); }
        catch (ArgumentException) { return Error("Invalid JSON"); }
        catch (InvalidOperationException) { return Error("Invalid JSON"); }
    }

    private static void Main()
    {
        var provider = new Provider();
        using (var input = new StreamReader(Console.OpenStandardInput(), Utf8))
        using (var output = new StreamWriter(Console.OpenStandardOutput(), Utf8))
        {
            output.NewLine = "\n";
            output.AutoFlush = true;
            string line;
            while ((line = input.ReadLine()) != null)
                output.WriteLine(Json.Serialize(provider.Parse(line)));
        }
    }
}
