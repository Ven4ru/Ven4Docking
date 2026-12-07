using System.Net;
using System.Net.Http.Json;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Ven4Docking.Core.Models;

namespace Ven4Docking.Core.Admin;

public sealed class AdminException : Exception
{
    public AdminException(HttpStatusCode? status, string message, Exception? inner = null) : base(message, inner) => Status = status;

    /// <summary>Null when the agent could not be reached at all.</summary>
    public HttpStatusCode? Status { get; }

    public bool AgentUnreachable => Status is null;

    /// <summary>The agent runs but has no such method: an older version (1.0 answers 404 to the 1.1 admin API).</summary>
    public bool AgentTooOld => Status is HttpStatusCode.NotFound or HttpStatusCode.MethodNotAllowed;
}

/// <summary>
/// Client of the editor API of the agent (spec §3.5, plan «API редактора»): http://127.0.0.1:{port}/admin/*,
/// header <c>X-Admin-Key</c> = content of admin.key.
/// </summary>
public sealed class AdminClient : IDisposable
{
    public const string KeyHeader = "X-Admin-Key";

    private static readonly TimeSpan DefaultTimeout = TimeSpan.FromSeconds(10);

    /// <summary>The agent downloads the calendar for up to 20 s (spec 1.2 §8).</summary>
    private static readonly TimeSpan CalendarTimeout = TimeSpan.FromSeconds(30);

    private readonly HttpClient _http;
    private readonly Func<string?> _key;

    public AdminClient(HttpClient http, Func<string?> keyProvider)
    {
        _http = http;
        _key = keyProvider;
    }

    public static AdminClient Create(int port, Func<string?> keyProvider, HttpMessageHandler? handler = null)
    {
        var http = handler is null ? new HttpClient() : new HttpClient(handler, disposeHandler: false);
        http.BaseAddress = new Uri($"http://127.0.0.1:{port}/");
        http.Timeout = CalendarTimeout + TimeSpan.FromSeconds(5); // each request has its own, shorter limit
        return new AdminClient(http, keyProvider);
    }

    public Uri BaseAddress => _http.BaseAddress!;

    /// <summary>Null when the agent is not running (no exception: the editor polls this).</summary>
    public async Task<AgentStatus?> TryGetStatusAsync(CancellationToken ct = default)
    {
        try { return await GetAsync<AgentStatus>("admin/status", ct).ConfigureAwait(false); }
        catch (AdminException) { return null; }
    }

    public Task<DockConfig?> GetConfigAsync(CancellationToken ct = default) => GetAsync<DockConfig>("admin/config", ct);

    public Task PutConfigAsync(DockConfig config, CancellationToken ct = default) =>
        SendAsync(HttpMethod.Put, "admin/config", config, ct);

    public async Task<PanelLayout?> GetLayoutAsync(string phoneId, CancellationToken ct = default)
    {
        try { return await GetAsync<PanelLayout>("admin/layouts/" + Uri.EscapeDataString(phoneId), ct).ConfigureAwait(false); }
        catch (AdminException e) when (e.Status == HttpStatusCode.NotFound) { return null; }
    }

    /// <summary>PUT /admin/layouts/{phone}. 400 {"error":"overlap","blocks":[…]} is returned as a failed <see cref="SaveResult"/>.</summary>
    public async Task<SaveResult> PutLayoutAsync(string phoneId, PanelLayout layout, CancellationToken ct = default)
    {
        using var resp = await RawAsync(HttpMethod.Put, "admin/layouts/" + Uri.EscapeDataString(phoneId), layout, ct).ConfigureAwait(false);
        string body = await resp.Content.ReadAsStringAsync(ct).ConfigureAwait(false);
        if (resp.IsSuccessStatusCode)
        {
            int? version = null;
            try
            {
                if (!string.IsNullOrWhiteSpace(body) && JsonNode.Parse(body) is JsonObject o && o["version"] is JsonValue v && v.TryGetValue<int>(out int ver))
                    version = ver;
            }
            catch (JsonException) { }
            return SaveResult.Success(version);
        }
        if (resp.StatusCode == HttpStatusCode.BadRequest)
        {
            try
            {
                var err = JsonNode.Parse(body) as JsonObject;
                // «auto» names rules, everything else names blocks
                var blocks = ((err?["blocks"] ?? err?["rules"]) as JsonArray)?.Select(n => n?.GetValue<string>() ?? "").ToList();
                return new SaveResult(false, err?["error"]?.GetValue<string>() ?? "bad-request", blocks);
            }
            catch (JsonException) { return new SaveResult(false, "bad-request"); }
        }
        throw new AdminException(resp.StatusCode, $"PUT layout: {(int)resp.StatusCode} {body}");
    }

    public async Task<IReadOnlyList<PhoneInfo>> GetPhonesAsync(CancellationToken ct = default) =>
        await GetAsync<List<PhoneInfo>>("admin/phones", ct).ConfigureAwait(false) ?? new List<PhoneInfo>();

    public Task RevokePhoneAsync(string id, CancellationToken ct = default) =>
        SendAsync(HttpMethod.Post, $"admin/phones/{Uri.EscapeDataString(id)}/revoke", null, ct);

    /// <summary>POST /admin/phones/token {name, model} → {id, token}: pairing without a code, for the adb wizard.</summary>
    public async Task<PhoneTokenResult> CreatePhoneTokenAsync(string name, string model, CancellationToken ct = default) =>
        await SendAsync<PhoneTokenResult>(HttpMethod.Post, "admin/phones/token", new { name, model }, ct).ConfigureAwait(false)
        ?? throw new AdminException(null, "Empty token response");

    public async Task<IReadOnlyList<PairRequest>> GetPairsAsync(CancellationToken ct = default) =>
        await GetAsync<List<PairRequest>>("admin/pairs", ct).ConfigureAwait(false) ?? new List<PairRequest>();

    public Task AcceptPairAsync(string pairId, CancellationToken ct = default) =>
        SendAsync(HttpMethod.Post, $"admin/pairs/{Uri.EscapeDataString(pairId)}/accept", null, ct);

    public Task DenyPairAsync(string pairId, CancellationToken ct = default) =>
        SendAsync(HttpMethod.Post, $"admin/pairs/{Uri.EscapeDataString(pairId)}/deny", null, ct);

    public async Task<ServerTestResult> TestServerAsync(ServerEntry server, CancellationToken ct = default) =>
        await SendAsync<ServerTestResult>(HttpMethod.Post, "admin/servers/test", server, ct).ConfigureAwait(false)
        ?? new ServerTestResult { Ok = false, Err = "empty response" };

    public async Task<IReadOnlyList<AiSourceInfo>> GetAiSourcesAsync(CancellationToken ct = default) =>
        await GetAsync<List<AiSourceInfo>>("admin/ai/sources", ct).ConfigureAwait(false) ?? new List<AiSourceInfo>();

    public Task ReloadAsync(CancellationToken ct = default) => SendAsync(HttpMethod.Post, "admin/reload", null, ct);

    // ---- 1.1 (an older agent answers 404: AdminException.AgentTooOld) ----

    public async Task<NotifyAppsResponse> GetNotifyAppsAsync(CancellationToken ct = default) =>
        await GetAsync<NotifyAppsResponse>("admin/notify/apps", ct).ConfigureAwait(false) ?? new NotifyAppsResponse();

    public async Task<AudioDevicesResponse> GetAudioDevicesAsync(CancellationToken ct = default) =>
        await GetAsync<AudioDevicesResponse>("admin/audio/devices", ct).ConfigureAwait(false) ?? new AudioDevicesResponse();

    /// <summary>POST /admin/obs/test {host, port, passwordDpapi?}: the password travels encrypted, as in config.json.</summary>
    public async Task<ObsTestResult> TestObsAsync(string host, int port, string? passwordDpapi, CancellationToken ct = default) =>
        await SendAsync<ObsTestResult>(HttpMethod.Post, "admin/obs/test", new ObsSettings { Host = host, Port = port, PasswordDpapi = passwordDpapi }, ct)
            .ConfigureAwait(false)
        ?? new ObsTestResult { Ok = false, Error = "empty response" };

    public async Task<IReadOnlyList<ProcessInfo>> GetProcessesAsync(CancellationToken ct = default) =>
        await GetAsync<List<ProcessInfo>>("admin/processes", ct).ConfigureAwait(false) ?? new List<ProcessInfo>();

    public async Task<WolInfo> GetWolAsync(CancellationToken ct = default) =>
        await GetAsync<WolInfo>("admin/wol", ct).ConfigureAwait(false) ?? new WolInfo();

    // ---- 1.2 ----

    public async Task<StatusDResponse> GetStatusDAsync(CancellationToken ct = default) =>
        await GetAsync<StatusDResponse>("admin/status-d", ct).ConfigureAwait(false) ?? new StatusDResponse();

    /// <summary>POST /admin/calendar/test {urlDpapi}: the link travels encrypted, as in config.json.</summary>
    public async Task<CalendarTestResult> TestCalendarAsync(string urlDpapi, CancellationToken ct = default) =>
        await SendAsync<CalendarTestResult>(HttpMethod.Post, "admin/calendar/test", new { urlDpapi }, ct, CalendarTimeout).ConfigureAwait(false)
        ?? new CalendarTestResult { Ok = false, Error = "empty response" };

    /// <summary>POST /admin/qr {text}: shows a link on the «QR» blocks; an empty text removes it.</summary>
    public Task SendQrAsync(string text, CancellationToken ct = default) =>
        SendAsync(HttpMethod.Post, "admin/qr", new { text }, ct);

    public async Task<AlertsResponse> GetAlertsAsync(CancellationToken ct = default) =>
        await GetAsync<AlertsResponse>("admin/alerts", ct).ConfigureAwait(false) ?? new AlertsResponse();

    // ---- 1.3: camera module (an agent without it answers 404: AdminException.AgentTooOld) ----

    public async Task<CameraStatus> GetCameraAsync(CancellationToken ct = default) =>
        await GetAsync<CameraStatus>("admin/camera", ct).ConfigureAwait(false) ?? new CameraStatus();

    /// <summary>POST /admin/camera {op:"start", phone}: the phone asks «Включить камеру для ПК?»; state becomes «asking».</summary>
    public async Task<CameraOpResult> StartCameraAsync(string phoneId, CancellationToken ct = default) =>
        await SendAsync<CameraOpResult>(HttpMethod.Post, "admin/camera", new { op = "start", phone = phoneId }, ct).ConfigureAwait(false)
        ?? new CameraOpResult { Ok = false, Error = "empty response" };

    public async Task<CameraOpResult> StopCameraAsync(CancellationToken ct = default) =>
        await SendAsync<CameraOpResult>(HttpMethod.Post, "admin/camera", new { op = "stop" }, ct).ConfigureAwait(false)
        ?? new CameraOpResult { Ok = false, Error = "empty response" };

    /// <summary>POST /admin/camera {op:"trustNetwork", gatewayMac}: «Это ваша сеть? Запомнить» for the network shown.</summary>
    public async Task<CameraOpResult> TrustNetworkAsync(string gatewayMac, CancellationToken ct = default) =>
        await SendAsync<CameraOpResult>(HttpMethod.Post, "admin/camera", new { op = "trustNetwork", gatewayMac }, ct).ConfigureAwait(false)
        ?? new CameraOpResult { Ok = false, Error = "empty response" };

    public async Task<CameraOpResult> ForgetNetworkAsync(string gatewayMac, CancellationToken ct = default) =>
        await SendAsync<CameraOpResult>(HttpMethod.Post, "admin/camera", new { op = "forgetNetwork", gatewayMac }, ct).ConfigureAwait(false)
        ?? new CameraOpResult { Ok = false, Error = "empty response" };

    // ---- 1.4: monitor module (an agent without it answers 404: AdminException.AgentTooOld) ----

    public async Task<MonitorStatus> GetMonitorAsync(CancellationToken ct = default) =>
        await GetAsync<MonitorStatus>("admin/monitor", ct).ConfigureAwait(false) ?? new MonitorStatus();

    /// <summary>POST /admin/monitor {op:"stop"}: the phone goes back to the panel, the virtual screen disappears.</summary>
    public Task<MonitorOpResult> StopMonitorAsync(CancellationToken ct = default) => MonitorOpAsync(new { op = "stop" }, ct);

    /// <summary>POST /admin/monitor {op:"start", phone}: as the panel's «Стать монитором»; 409/412 come back as a failed result.</summary>
    public Task<MonitorOpResult> StartMonitorAsync(string phoneId, CancellationToken ct = default) =>
        MonitorOpAsync(new { op = "start", phone = phoneId }, ct);

    private async Task<MonitorOpResult> MonitorOpAsync(object body, CancellationToken ct)
    {
        using var resp = await RawAsync(HttpMethod.Post, "admin/monitor", body, ct).ConfigureAwait(false);
        string text = await resp.Content.ReadAsStringAsync(ct).ConfigureAwait(false);
        if (resp.StatusCode is HttpStatusCode.Conflict or HttpStatusCode.PreconditionFailed)
            return new MonitorOpResult { Ok = false, Error = ErrorOf(text) ?? ((int)resp.StatusCode).ToString() };
        if (!resp.IsSuccessStatusCode) throw new AdminException(resp.StatusCode, $"{(int)resp.StatusCode}: {text}");
        if (string.IsNullOrWhiteSpace(text)) return new MonitorOpResult();
        try { return JsonSerializer.Deserialize<MonitorOpResult>(text, JsonDefaults.Options) ?? new MonitorOpResult(); }
        catch (JsonException) { return new MonitorOpResult(); }
    }

    private static string? ErrorOf(string body)
    {
        try { return JsonNode.Parse(body) is JsonObject o && o["error"] is JsonValue v && v.TryGetValue<string>(out var s) ? s : null; }
        catch (JsonException) { return null; }
    }

    // ---- plumbing ----

    private async Task<T?> GetAsync<T>(string path, CancellationToken ct)
    {
        using var resp = await RawAsync(HttpMethod.Get, path, null, ct).ConfigureAwait(false);
        await EnsureOk(resp, ct).ConfigureAwait(false);
        return await resp.Content.ReadFromJsonAsync<T>(JsonDefaults.Options, ct).ConfigureAwait(false);
    }

    private async Task SendAsync(HttpMethod method, string path, object? body, CancellationToken ct)
    {
        using var resp = await RawAsync(method, path, body, ct).ConfigureAwait(false);
        await EnsureOk(resp, ct).ConfigureAwait(false);
    }

    private async Task<T?> SendAsync<T>(HttpMethod method, string path, object? body, CancellationToken ct, TimeSpan? timeout = null)
    {
        using var resp = await RawAsync(method, path, body, ct, timeout).ConfigureAwait(false);
        await EnsureOk(resp, ct).ConfigureAwait(false);
        return await resp.Content.ReadFromJsonAsync<T>(JsonDefaults.Options, ct).ConfigureAwait(false);
    }

    private async Task<HttpResponseMessage> RawAsync(HttpMethod method, string path, object? body, CancellationToken ct, TimeSpan? timeout = null)
    {
        using var req = new HttpRequestMessage(method, path);
        string? key = _key();
        if (!string.IsNullOrEmpty(key)) req.Headers.TryAddWithoutValidation(KeyHeader, key);
        if (body is not null)
        {
            string json = body switch
            {
                string s => s,
                _ => JsonSerializer.Serialize(body, body.GetType(), JsonDefaults.Compact),
            };
            req.Content = new StringContent(json, Encoding.UTF8, "application/json");
        }
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
        limit.CancelAfter(timeout ?? DefaultTimeout);
        try
        {
            return await _http.SendAsync(req, limit.Token).ConfigureAwait(false);
        }
        catch (HttpRequestException e) { throw new AdminException(null, e.Message, e); }
        catch (TaskCanceledException e) when (!ct.IsCancellationRequested) { throw new AdminException(null, "timeout", e); }
    }

    private static async Task EnsureOk(HttpResponseMessage resp, CancellationToken ct)
    {
        if (resp.IsSuccessStatusCode) return;
        string text = await resp.Content.ReadAsStringAsync(ct).ConfigureAwait(false);
        throw new AdminException(resp.StatusCode, $"{(int)resp.StatusCode}: {text}");
    }

    public void Dispose() => _http.Dispose();
}
