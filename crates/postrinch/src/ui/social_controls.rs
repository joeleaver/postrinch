//! The looks Social's forms share: fields, hints and buttons.

pub const CSS: &str = r#"
.social-field { display: flex; flex-direction: column; gap: 4px; margin-bottom: 12px; }
.social-label { font-size: 12px; color: var(--muted); font-weight: 600; }
.social-hint { margin: 4px 0 0; color: var(--muted); font-size: 12.5px; }
.social-hint.flush { margin: 0; }
.social-btn {
    padding: 5px 12px; border: 1px solid var(--field); border-radius: 6px;
    background: var(--surface); color: var(--ink); font: inherit; font-size: 13px; cursor: pointer;
}
.social-btn:hover { background: var(--hover); }
.social-btn.filled { background: var(--accent); border-color: var(--accent); color: #fff; }
.social-btn.filled:disabled { opacity: 0.5; cursor: default; }
.social-btn.red { color: var(--danger); border-color: var(--danger); }
.social-btn.danger { background: var(--danger); border-color: var(--danger); color: #fff; }
"#;
