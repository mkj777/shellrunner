//! Eingebetteter Browser: je Browser-Bereich ein eigenes WebView2 als Kind des
//! Hauptfensters. Die Oberfläche meldet Position und Größe des Platzhalters,
//! Navigation und Seitentitel gehen als Events zurück.
//! Fremde Seiten bekommen keine Rechte: die Capability gilt nur für lokale Inhalte.

use serde::Serialize;
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Url, Webview, WebviewUrl};

#[derive(Clone, Serialize)]
struct NavPayload {
    label: String,
    url: String,
    loading: bool,
}

#[derive(Clone, Serialize)]
struct TitlePayload {
    label: String,
    title: String,
}

fn parse(url: &str) -> Result<Url, String> {
    let u: Url = url
        .parse()
        .map_err(|_| format!("Ungültige Adresse: {url}"))?;
    match u.scheme() {
        "http" | "https" | "about" | "file" => Ok(u),
        s => Err(format!("Schema „{s}“ wird nicht unterstützt")),
    }
}

fn webview(app: &AppHandle, label: &str) -> Result<Webview, String> {
    app.get_webview(label)
        .ok_or_else(|| "Browser nicht gefunden".into())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn browser_open(
    app: AppHandle,
    label: String,
    url: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<(), String> {
    let window = app.get_window("main").ok_or("Hauptfenster fehlt")?;
    let target = parse(&url)?;

    let (a1, l1) = (app.clone(), label.clone());
    let (a2, l2) = (app.clone(), label.clone());
    let (a3, l3) = (app.clone(), label.clone());
    let builder = WebviewBuilder::new(&label, WebviewUrl::External(target))
        .on_page_load(move |wv, payload| {
            let url = wv.url().map(|u| u.to_string()).unwrap_or_default();
            let loading = matches!(payload.event(), PageLoadEvent::Started);
            let _ = a1.emit(
                "browser-nav",
                NavPayload {
                    label: l1.clone(),
                    url,
                    loading,
                },
            );
        })
        .on_document_title_changed(move |_wv, title| {
            let _ = a2.emit(
                "browser-title",
                TitlePayload {
                    label: l2.clone(),
                    title,
                },
            );
        })
        // Links mit target=_blank im selben Bereich öffnen statt in einem Popup-Fenster
        .on_new_window(move |url, _features| {
            if let Some(wv) = a3.get_webview(&l3) {
                let _ = wv.navigate(url);
            }
            NewWindowResponse::Deny
        });

    window
        .add_child(
            builder,
            LogicalPosition::new(x, y),
            LogicalSize::new(w.max(1.0), h.max(1.0)),
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn browser_bounds(
    app: AppHandle,
    label: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<(), String> {
    let wv = webview(&app, &label)?;
    wv.set_position(LogicalPosition::new(x, y))
        .map_err(|e| e.to_string())?;
    wv.set_size(LogicalSize::new(w.max(1.0), h.max(1.0)))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn browser_visible(app: AppHandle, label: String, visible: bool) -> Result<(), String> {
    let wv = webview(&app, &label)?;
    if visible { wv.show() } else { wv.hide() }.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn browser_navigate(app: AppHandle, label: String, url: String) -> Result<(), String> {
    webview(&app, &label)?
        .navigate(parse(&url)?)
        .map_err(|e| e.to_string())
}

/// back | forward | reload
#[tauri::command]
pub fn browser_action(app: AppHandle, label: String, action: String) -> Result<(), String> {
    let js = match action.as_str() {
        "back" => "history.back()",
        "forward" => "history.forward()",
        "reload" => "location.reload()",
        _ => return Err("Unbekannte Aktion".into()),
    };
    webview(&app, &label)?.eval(js).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn browser_focus(app: AppHandle, label: String) -> Result<(), String> {
    webview(&app, &label)?
        .set_focus()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn browser_close(app: AppHandle, label: String) {
    if let Some(wv) = app.get_webview(&label) {
        let _ = wv.close();
    }
}

/// Beim Start der Oberfläche: Browser einer früheren Sitzung (z. B. nach Neuladen) entfernen
#[tauri::command]
pub fn browser_close_all(app: AppHandle, webview: Webview) {
    // Nur die Hauptoberfläche räumt auf: lädt ein Browser-Bereich wmux selbst
    // (z. B. localhost:1430), darf dessen Start nicht alle Browser schließen.
    if webview.label() != "main" {
        return;
    }
    for (label, wv) in app.webviews() {
        if label != "main" {
            let _ = wv.close();
        }
    }
}
