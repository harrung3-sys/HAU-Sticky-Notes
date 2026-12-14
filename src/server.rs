use axum::{
    body::Body,
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    http::{header, HeaderValue, Request, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Json, Response},
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use qrcode::{render::svg, QrCode};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::broadcast;

pub const PORT: u16 = 3456;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoItem {
    pub id: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub due: String,
    #[serde(default)]
    pub level: u8,
    #[serde(default)]
    pub collapsed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteBlock {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub todos: Vec<TodoItem>,
    #[serde(default)]
    pub images: Vec<String>,
    #[serde(default)]
    pub level: u8,
    #[serde(default)]
    pub collapsed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default = "default_true")]
    pub show_text: bool,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub todos: Vec<TodoItem>,
    #[serde(default)]
    pub drawing: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub images: Vec<String>,
    #[serde(default)]
    pub blocks: Vec<NoteBlock>,
    #[serde(default = "default_coord")]
    pub x: f64,
    #[serde(default = "default_coord")]
    pub y: f64,
    #[serde(default = "default_size")]
    pub size: f64,
    #[serde(default)]
    pub tilt: f64,
    #[serde(default)]
    pub tint: usize,
    #[serde(default)]
    pub pin_color: usize,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub monitor: usize,
    #[serde(default = "now_ms")]
    pub created_at: u64,
    #[serde(default = "now_ms")]
    pub updated_at: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotePatch {
    pub id: String,
    pub mode: Option<String>,
    pub show_text: Option<bool>,
    pub text: Option<String>,
    pub todos: Option<Vec<TodoItem>>,
    pub drawing: Option<String>,
    pub image: Option<String>,
    pub images: Option<Vec<String>>,
    pub blocks: Option<Vec<NoteBlock>>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub size: Option<f64>,
    pub tilt: Option<f64>,
    pub tint: Option<usize>,
    pub pin_color: Option<usize>,
    pub locked: Option<bool>,
    pub visible: Option<bool>,
    pub monitor: Option<usize>,
    pub created_at: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ClientMsg {
    Create { note: Note },
    Update { note: NotePatch },
    Delete { id: String },
}

#[derive(Debug, Clone, Serialize)]
struct ServerMsg {
    #[serde(rename = "type")]
    kind: &'static str,
    notes: Vec<Note>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InfoResponse {
    ip: String,
    port: u16,
    mobile_url: String,
    qr_data_url: String,
}

#[derive(Clone)]
struct AppState {
    notes: Arc<Mutex<Vec<Note>>>,
    data_file: PathBuf,
    tx: broadcast::Sender<String>,
    activate_tx: tokio::sync::mpsc::UnboundedSender<()>,
}

fn default_mode() -> String {
    "mixed".to_string()
}

fn default_true() -> bool {
    true
}

fn default_coord() -> f64 {
    60.0
}

fn default_size() -> f64 {
    275.0
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn default_notes() -> Vec<Note> {
    vec![
        Note {
            id: "note-1".into(),
            mode: "mixed".into(),
            show_text: true,
            text: "".into(),
            todos: vec![],
            drawing: None,
            image: None,
            images: vec![],
            blocks: vec![NoteBlock {
                id: "b-1".into(),
                kind: "text".into(),
                text: "Mua cà phê rang xay\n(2 gói Robusta)".into(),
                todos: vec![],
                images: vec![],
                level: 0,
                collapsed: false,
            }],
            x: 40.0,
            y: 70.0,
            size: 275.0,
            tilt: -1.5,
            tint: 0,
            pin_color: 0,
            locked: false,
            monitor: 0,
            visible: true,
            created_at: now_ms(),
            updated_at: now_ms(),
        },
        Note {
            id: "note-2".into(),
            mode: "mixed".into(),
            show_text: true,
            text: "".into(),
            todos: vec![],
            drawing: None,
            image: None,
            images: vec![],
            blocks: vec![
                NoteBlock {
                    id: "b-2a".into(),
                    kind: "text".into(),
                    text: "Kế hoạch hôm nay:".into(),
                    todos: vec![],
                    images: vec![],
                    level: 0,
                    collapsed: false,
                },
                NoteBlock {
                    id: "b-2b".into(),
                    kind: "todo".into(),
                    text: "".into(),
                    todos: vec![
                        TodoItem { id: "t1".into(), text: "Quay video TikTok".into(), done: false, due: "2026-12-10T14:00".into(), level: 0, collapsed: false },
                        TodoItem { id: "t2".into(), text: "Gửi báo giá khách".into(), done: true, due: "".into(), level: 0, collapsed: false },
                    ],
                    images: vec![],
                    level: 0,
                    collapsed: false,
                },
            ],
            x: 330.0,
            y: 90.0,
            size: 275.0,
            tilt: 1.4,
            tint: 1,
            pin_color: 1,
            locked: false,
            monitor: 0,
            visible: true,
            created_at: now_ms(),
            updated_at: now_ms(),
        },
    ]
}

pub fn load_notes(path: &PathBuf) -> Vec<Note> {
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str::<Vec<Note>>(&raw) {
            return parsed;
        }
    }
    // Recover from backup if main file was interrupted during shutdown
    let backup = path.with_extension("backup.json");
    if let Ok(raw) = fs::read_to_string(&backup) {
        if let Ok(parsed) = serde_json::from_str::<Vec<Note>>(&raw) {
            save_notes(path, &parsed);
            return parsed;
        }
    }
    let notes = default_notes();
    save_notes(path, &notes);
    notes
}

fn save_notes(path: &PathBuf, notes: &[Note]) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(notes) {
        let tmp = path.with_extension("json.tmp");
        if let Ok(mut file) = fs::File::create(&tmp) {
            use std::io::Write;
            if file.write_all(json.as_bytes()).is_ok() && file.sync_all().is_ok() {
                let _ = fs::rename(&tmp, path);
            }
        }
        if !notes.is_empty() {
            let backup = path.with_extension("backup.json");
            let _ = fs::write(backup, json);
        }
    }
}

async fn get_info() -> Json<InfoResponse> {
    let ip = local_ip_address::local_ip()
        .map(|addr| addr.to_string())
        .unwrap_or_else(|_| "127.0.0.1".into());
    let mobile_url = format!("http://{}:{}/mobile.html", ip, PORT);

    let svg_str = QrCode::new(mobile_url.as_bytes())
        .map(|code| {
            code.render::<svg::Color>()
                .min_dimensions(220, 220)
                .dark_color(svg::Color("#0f172a"))
                .light_color(svg::Color("#ffffff"))
                .build()
        })
        .unwrap_or_default();

    let encoded_svg = url_encode_svg(&svg_str);
    let qr_data_url = format!("data:image/svg+xml;utf8,{}", encoded_svg);

    Json(InfoResponse {
        ip,
        port: PORT,
        mobile_url,
        qr_data_url,
    })
}

fn url_encode_svg(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'#' => out.push_str("%23"),
            b'<' => out.push_str("%3C"),
            b'>' => out.push_str("%3E"),
            b'"' => out.push_str("%22"),
            b'\n' | b'\r' => {}
            _ => out.push(b as char),
        }
    }
    out
}

async fn get_notes(State(state): State<AppState>) -> Json<Vec<Note>> {
    let notes = state.notes.lock().unwrap().clone();
    Json(notes)
}

async fn ensure_visible(State(state): State<AppState>) -> Json<Vec<Note>> {
    let _ = state.activate_tx.send(());
    let maybe_sync = {
        let mut guard = state.notes.lock().unwrap();
        let has_visible = guard.iter().any(|n| n.visible);
        if !has_visible {
            let now = now_ms();
            let note = Note {
                id: format!("note-{}", now),
                mode: "mixed".into(),
                show_text: true,
                text: "".into(),
                todos: vec![],
                drawing: None,
                image: None,
                images: vec![],
                blocks: vec![NoteBlock {
                    id: format!("b-{}", now),
                    kind: "text".into(),
                    text: "Ghi chú mới...".into(),
                    todos: vec![],
                    images: vec![],
                    level: 0,
                    collapsed: false,
                }],
                x: 80.0,
                y: 80.0,
                size: 275.0,
                tilt: -1.2,
                tint: 0,
                pin_color: 0,
                locked: false,
                monitor: 0,
                visible: true,
                created_at: now,
                updated_at: now,
            };
            guard.insert(0, note);
            save_notes(&state.data_file, &guard);
            Some(guard.clone())
        } else {
            None
        }
    };

    if let Some(updated_notes) = maybe_sync {
        if let Ok(payload) = serde_json::to_string(&ServerMsg {
            kind: "sync",
            notes: updated_notes.clone(),
        }) {
            let _ = state.tx.send(payload);
        }
        return Json(updated_notes);
    }

    let notes = state.notes.lock().unwrap().clone();
    Json(notes)
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(|socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx = state.tx.subscribe();

    // Send initial notes
    {
        let notes = state.notes.lock().unwrap().clone();
        if let Ok(json) = serde_json::to_string(&ServerMsg {
            kind: "init",
            notes,
        }) {
            let _ = sender.send(Message::Text(json)).await;
        }
    }

    let send_task = tokio::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            if sender.send(Message::Text(msg)).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(Message::Text(text))) = receiver.next().await {
        if let Ok(cmd) = serde_json::from_str::<ClientMsg>(&text) {
            let updated_notes = {
                let mut guard = state.notes.lock().unwrap();
                match cmd {
                    ClientMsg::Create { note } => {
                        guard.insert(0, note);
                    }
                    ClientMsg::Update { note: patch } => {
                        if let Some(target) = guard.iter_mut().find(|n| n.id == patch.id) {
                            if let Some(m) = patch.mode {
                                target.mode = m;
                            }
                            if let Some(st) = patch.show_text {
                                target.show_text = st;
                            }
                            if let Some(t) = patch.text {
                                target.text = t;
                            }
                            if let Some(todos) = patch.todos {
                                target.todos = todos;
                            }
                            if let Some(d) = patch.drawing {
                                target.drawing = if d.is_empty() { None } else { Some(d) };
                            }
                            if let Some(img) = patch.image {
                                target.image = if img.is_empty() { None } else { Some(img) };
                            }
                            if let Some(imgs) = patch.images {
                                target.images = imgs;
                            }
                            if let Some(blocks) = patch.blocks {
                                target.blocks = blocks;
                            }
                            if let Some(x) = patch.x {
                                target.x = x;
                            }
                            if let Some(y) = patch.y {
                                target.y = y;
                            }
                            if let Some(sz) = patch.size {
                                target.size = sz.clamp(180.0, 520.0);
                            }
                            if let Some(tilt) = patch.tilt {
                                target.tilt = tilt;
                            }
                            if let Some(tint) = patch.tint {
                                target.tint = tint;
                            }
                            if let Some(pin_color) = patch.pin_color {
                                target.pin_color = pin_color;
                            }
                            if let Some(mon) = patch.monitor {
                                target.monitor = mon;
                            }
                            if let Some(locked) = patch.locked {
                                target.locked = locked;
                            }
                            if let Some(vis) = patch.visible {
                                target.visible = vis;
                            }
                            if let Some(ca) = patch.created_at {
                                target.created_at = ca;
                            }
                            target.updated_at = now_ms();
                        }
                    }
                    ClientMsg::Delete { id } => {
                        guard.retain(|n| n.id != id);
                    }
                }
                save_notes(&state.data_file, &guard);
                guard.clone()
            };

            if let Ok(payload) = serde_json::to_string(&ServerMsg {
                kind: "sync",
                notes: updated_notes,
            }) {
                let _ = state.tx.send(payload);
            }
        }
    }

    send_task.abort();
}

async fn serve_embedded(req: Request<Body>) -> Response {
    let path = req.uri().path().trim_start_matches('/');
    let (bytes, mime): (&'static [u8], &'static str) = match path {
        "desktop.html" => (include_bytes!("../public/desktop.html"), "text/html; charset=utf-8"),
        "toast.html" => (include_bytes!("../public/toast.html"), "text/html; charset=utf-8"),
        "mobile.html" | "" => (include_bytes!("../public/mobile.html"), "text/html; charset=utf-8"),
        "notch.html" => (include_bytes!("../public/notch.html"), "text/html; charset=utf-8"),
        "styles.css" => (include_bytes!("../public/styles.css"), "text/css; charset=utf-8"),
        "shared.js" => (include_bytes!("../public/shared.js"), "application/javascript; charset=utf-8"),
        "paper-picker.js" => (include_bytes!("../public/paper-picker.js"), "application/javascript; charset=utf-8"),
        "manifest.json" => (include_bytes!("../public/manifest.json"), "application/manifest+json"),
        "assets/sticky_note.png" => (include_bytes!("../public/assets/sticky_note.png"), "image/png"),
        "assets/pushpin.png" => (include_bytes!("../public/assets/pushpin.png"), "image/png"),
        "assets/PatrickHand.ttf" => (include_bytes!("../public/assets/PatrickHand.ttf"), "font/ttf"),
        _ => return (StatusCode::NOT_FOUND, "Not Found").into_response(),
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub async fn run_server(
    std_listener: std::net::TcpListener,
    initial_notes: Vec<Note>,
    data_file: PathBuf,
    activate_tx: tokio::sync::mpsc::UnboundedSender<()>,
) {
    let (tx, _rx) = broadcast::channel::<String>(64);

    let state = AppState {
        notes: Arc::new(Mutex::new(initial_notes)),
        data_file,
        tx,
        activate_tx,
    };

    let app = Router::new()
        .route("/api/info", get(get_info))
        .route("/api/notes", get(get_notes))
        .route("/api/ensure-visible", axum::routing::post(ensure_visible))
        .route("/api/autostart", get(get_autostart).post(set_autostart))
        .route(
            "/api/convert-image",
            axum::routing::post(convert_image)
                .layer(axum::extract::DefaultBodyLimit::max(80 * 1024 * 1024)),
        )
        .route("/ws", get(ws_handler))
        .route("/", get(ws_or_static_redirect))
        .fallback(serve_embedded)
        .layer(middleware::from_fn(no_cache_middleware))
        .with_state(state);

    let _ = std_listener.set_nonblocking(true);
    let listener = tokio::net::TcpListener::from_std(std_listener)
        .expect("Failed to wrap std TcpListener");
    axum::serve(listener, app).await.ok();
}

async fn no_cache_middleware(req: Request<axum::body::Body>, next: Next) -> Response {
    let is_asset = req.uri().path().starts_with("/assets/");
    let mut res = next.run(req).await;
    let val = if is_asset {
        HeaderValue::from_static("public, max-age=86400, immutable")
    } else {
        HeaderValue::from_static("no-store, no-cache, must-revalidate")
    };
    res.headers_mut().insert(header::CACHE_CONTROL, val);
    res
}

#[derive(Deserialize)]
struct AutostartBody {
    enabled: bool,
}

#[derive(Serialize)]
struct AutostartResponse {
    enabled: bool,
}

const RUN_REG_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const APP_REG_NAME: &str = "HAU Sticky Notes";

#[cfg(windows)]
fn hidden_cmd(prog: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new(prog);
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    cmd
}

fn is_autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        if let Ok(out) = hidden_cmd("reg")
            .args(["query", RUN_REG_KEY, "/v", APP_REG_NAME])
            .output()
        {
            return out.status.success();
        }
    }
    false
}

async fn get_autostart() -> Json<AutostartResponse> {
    Json(AutostartResponse {
        enabled: is_autostart_enabled(),
    })
}

async fn set_autostart(Json(body): Json<AutostartBody>) -> Json<AutostartResponse> {
    #[cfg(windows)]
    {
        if body.enabled {
            let exe_path = std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| r"c:\Users\hau\Desktop\Apps\HAU Sticky Notes\HAU Sticky Notes.exe".into());
            let quoted = format!("\"{}\"", exe_path);
            let _ = hidden_cmd("reg")
                .args(["add", RUN_REG_KEY, "/v", APP_REG_NAME, "/t", "REG_SZ", "/d", &quoted, "/f"])
                .output();
        } else {
            let _ = hidden_cmd("reg")
                .args(["delete", RUN_REG_KEY, "/v", APP_REG_NAME, "/f"])
                .output();
        }
    }
    Json(AutostartResponse {
        enabled: is_autostart_enabled(),
    })
}

/// Convert image formats the WebView cannot decode (HEIC/HEIF, TIFF, ...) to JPEG.
/// Tries FFmpeg first, then falls back to Windows WIC (HEIF Image Extension).
async fn convert_image(headers: axum::http::HeaderMap, body: axum::body::Bytes) -> Response {
    let ext: String = headers
        .get("x-file-ext")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("bin")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect::<String>()
        .to_lowercase();
    let ext = if ext.is_empty() { "bin".to_string() } else { ext };

    let result = tokio::task::spawn_blocking(move || -> Option<Vec<u8>> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir();
        let in_path = dir.join(format!("hau_sticky_in_{}.{}", stamp, ext));
        let out_path = dir.join(format!("hau_sticky_out_{}.jpg", stamp));
        fs::write(&in_path, &body).ok()?;

        let mut ok = false;
        #[cfg(windows)]
        {
            // 1) FFmpeg (handles HEIC/HEIF, TIFF, AVIF, ... and auto-rotates)
            if let Ok(out) = hidden_cmd("ffmpeg")
                .args(["-y", "-v", "error", "-i"])
                .arg(&in_path)
                .args(["-frames:v", "1", "-q:v", "3"])
                .arg(&out_path)
                .output()
            {
                ok = out.status.success() && out_path.exists();
            }
            // 2) Windows WIC fallback (needs HEIF/HEVC Image Extensions)
            if !ok {
                let script = format!(
                    "$ErrorActionPreference='Stop'; Add-Type -AssemblyName PresentationCore; \
                     $s=[IO.File]::OpenRead('{inp}'); \
                     $d=[Windows.Media.Imaging.BitmapDecoder]::Create($s,[Windows.Media.Imaging.BitmapCreateOptions]::None,[Windows.Media.Imaging.BitmapCacheOption]::OnLoad); \
                     $e=New-Object Windows.Media.Imaging.JpegBitmapEncoder; $e.QualityLevel=90; \
                     $e.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($d.Frames[0])); \
                     $o=[IO.File]::Create('{outp}'); $e.Save($o); $o.Close(); $s.Close()",
                    inp = in_path.to_string_lossy().replace('\'', "''"),
                    outp = out_path.to_string_lossy().replace('\'', "''"),
                );
                if let Ok(out) = hidden_cmd("powershell")
                    .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                    .output()
                {
                    ok = out.status.success() && out_path.exists();
                }
            }
        }

        let data = if ok { fs::read(&out_path).ok() } else { None };
        let _ = fs::remove_file(&in_path);
        let _ = fs::remove_file(&out_path);
        data
    })
    .await
    .ok()
    .flatten();

    match result {
        Some(bytes) => ([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response(),
        None => (StatusCode::UNSUPPORTED_MEDIA_TYPE, "Cannot convert image").into_response(),
    }
}

async fn ws_or_static_redirect(ws: Option<WebSocketUpgrade>, State(state): State<AppState>) -> impl IntoResponse {
    match ws {
        Some(upgrade) => upgrade.on_upgrade(|s| handle_socket(s, state)).into_response(),
        None => axum::response::Redirect::temporary("/mobile.html").into_response(),
    }
}
