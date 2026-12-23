use std::{
    io::{IsTerminal, Write},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
struct Details {
    provider: Option<String>,
    model: Option<String>,
    status: Option<u16>,
    error: Option<String>,
    tokens_in: Option<u64>,
    tokens_out: Option<u64>,
    complete: bool,
}

pub struct RequestTrace {
    id: u64,
    app: String,
    started: Instant,
    details: Mutex<Details>,
}

pub fn clean(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect()
}

fn timestamp() -> String {
    chrono::Local::now()
        .format("%Y-%m-%d %H:%M:%S%.3f %:z")
        .to_string()
}

fn supports_color(terminal: bool, no_color: bool, dumb: bool) -> bool {
    terminal && !no_color && !dumb
}

fn write_line(label: &str, color: &str, text: &str) {
    let mut out = std::io::stdout().lock();
    let colored = supports_color(
        out.is_terminal(),
        std::env::var_os("NO_COLOR").is_some(),
        std::env::var_os("TERM").as_deref() == Some(std::ffi::OsStr::new("dumb")),
    );
    if colored {
        let _ = writeln!(
            out,
            "{}  \x1b[{}m{}\x1b[0m  {}",
            timestamp(),
            color,
            label,
            text
        );
    } else {
        let _ = writeln!(out, "{}  {}  {}", timestamp(), label, text);
    }
}

impl RequestTrace {
    pub fn start(app: &str, method: &str, endpoint: &str) -> Arc<Self> {
        let trace = Arc::new(Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            app: clean(app),
            started: Instant::now(),
            details: Mutex::new(Details::default()),
        });
        write_line(
            "START",
            "36",
            &format!(
                "#{}  {}  {} {}",
                trace.id,
                trace.app,
                clean(method),
                clean(endpoint)
            ),
        );
        trace
    }

    pub fn route(&self, provider: Option<&str>, model: &str) {
        let mut d = self.details.lock().unwrap();
        if let Some(provider) = provider {
            d.provider = Some(clean(provider));
        }
        if !model.is_empty() {
            d.model = Some(clean(model));
        }
    }

    pub fn usage(&self, counts: (Option<u64>, Option<u64>)) {
        let mut d = self.details.lock().unwrap();
        if counts.0.is_some() {
            d.tokens_in = counts.0;
        }
        if counts.1.is_some() {
            d.tokens_out = counts.1;
        }
    }

    pub fn status(&self, status: u16) {
        self.details.lock().unwrap().status = Some(status);
    }
    pub fn error(&self, error: &str) {
        self.details
            .lock()
            .unwrap()
            .error
            .get_or_insert_with(|| clean(error));
    }
    pub fn finish(&self) {
        self.details.lock().unwrap().complete = true;
    }
}

impl Drop for RequestTrace {
    fn drop(&mut self) {
        let d = self.details.lock().unwrap();
        let seconds = self.started.elapsed().as_secs_f64();
        let error = if !d.complete {
            Some("cancelled")
        } else {
            d.error.as_deref()
        };
        let failed = error.is_some() || d.status.is_some_and(|s| s >= 400);
        let count = |n: Option<u64>| n.map(|v| v.to_string()).unwrap_or_else(|| "—".into());
        let rate = d
            .tokens_out
            .filter(|_| seconds > 0.0)
            .map(|n| format!("{:.1}", n as f64 / seconds))
            .unwrap_or_else(|| "—".into());
        write_line(
            if failed { "ERROR" } else { "OK   " },
            if failed { "31" } else { "32" },
            &format!(
                "#{}  {}  {}/{}  {}  {} in  {} out  {:.3}s  {} out tok/s{}",
                self.id,
                self.app,
                d.provider.as_deref().unwrap_or("—"),
                d.model.as_deref().unwrap_or("—"),
                d.status
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "—".into()),
                count(d.tokens_in),
                count(d.tokens_out),
                seconds,
                rate,
                error.map(|e| format!("  {e}")).unwrap_or_default()
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn color_requires_terminal_and_respects_overrides() {
        assert!(supports_color(true, false, false));
        assert!(!supports_color(false, false, false));
        assert!(!supports_color(true, true, false));
        assert!(!supports_color(true, false, true));
    }

    #[test]
    fn sanitizes_terminal_control_characters_and_limits_length() {
        assert_eq!(clean("a\x1b[31m\nfoo"), "a[31mfoo");
        assert_eq!(clean(&"x".repeat(130)).len(), 120);
    }
}
