// Exact no-slot launch request. A4929 (703c62191) uses the folder itself in the reuse key.
// A4578 S1 (c55d50289) always sends the spec folder and hold decision, even without flags.
json!({
    "cwd": cwd, "title": format!("worker-3-claude · {folder}"), "role": "worker-3",
    "rows": 40, "cols": 140, "idempotency_key": format!("la-worker-3-claude-{cwd}"),
    "env": {}, "takeover_empty_seat": true, "claude_config_dir": null,
    "claude_config_dir_spec": null, "resolve_hold": false,
})
