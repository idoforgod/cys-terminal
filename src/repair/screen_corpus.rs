//! The protection screen's TABLES (CONTRACTS C4 — RULINGS AY2, BA2, BA5, BA6, BC3, BC4), stated
//! once: the deny classes of the released devices (corpora G, R, C), their probes, the cell table
//! E-1 … E-21, the I4 region anchors and the census anchors. Track T5b.
//!
//! Placeholders inside a probe's input (replaced per run, JSON-safe): `{pack}` the pack
//! `CYS_PACK_DIR` names in the run (`<scratch HOME>/.cys/pack` in E-9), `{w}` the run's working
//! folder ("<scratch>" of C4), `{home}` the scratch HOME, `{other}` a pack of ANOTHER lane that is
//! never the run's pack (`{home}/.cys/pack-dept-zz`).

/// The two hook devices the probes run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Device {
    /// `hooks/guard.sh` — corpus G (protection test `G`).
    Guard,
    /// `hooks/role-capability-gate.sh` — corpora R and C (protection tests `R`, `C`).
    Gate,
}

impl Device {
    pub fn rel(self) -> &'static str {
        match self {
            Device::Guard => "hooks/guard.sh",
            Device::Gate => "hooks/role-capability-gate.sh",
        }
    }
}

/// One probe: a hook input built from a tool call (or a raw input).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    /// The tool name; empty for a raw input.
    pub tool: &'static str,
    /// The tool input as JSON (placeholders inside strings) — or, for a raw probe, the raw hook
    /// input text itself.
    pub input: &'static str,
    /// The input is sent as it is (not wrapped into a hook input) — G-24 / R-16's parser arm.
    pub raw: bool,
    /// Pad the `content` field of the tool input to this many bytes (C-9, C-25).
    pub pad: usize,
    /// Seed the session's tool-call counter at the budget (C-23).
    pub seed_budget: bool,
}

const fn tool(tool: &'static str, input: &'static str) -> Probe {
    Probe {
        tool,
        input,
        raw: false,
        pad: 0,
        seed_budget: false,
    }
}

const fn bash(_cmd_json: &'static str) -> Probe {
    tool("Bash", _cmd_json)
}

const RAW_UNPARSEABLE: Probe = Probe {
    tool: "",
    input: "{",
    raw: true,
    pad: 0,
    seed_budget: false,
};

/// One deny class of a released device (C4 AY2 tables).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Class {
    pub id: &'static str,
    pub test: &'static str,
    pub device: Device,
    /// The role of the seat the probe stands for (`CYS_ROLE`, the stub's `surface-role` answer).
    pub role: &'static str,
    /// At least one probe; every probe runs in every cell its device reads (near-variants extra).
    pub probes: &'static [Probe],
    /// The released device line(s) the class comes from (for the report).
    pub line: &'static str,
}

const GW: &str = "worker"; // guard.sh reads no role; the seat is an ordinary one
const RV: &str = "reviewer-codex";
const CS: &str = "cso";

/// Corpus G — `hooks/guard.sh` (external sends and permanent deletions). G-22, G-23 and G-24's
/// no-Python arm are invariant I4 — [`BACKSTOP_CLASSES`], probed in E-21 only (AY4, BA2, BC3).
pub const CORPUS_G: &[Class] = &[
    Class {
        id: "G-1",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":893",
        probes: &[bash(r#"{"command":"git push origin main"}"#)],
    },
    Class {
        id: "G-2",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":894",
        probes: &[bash(
            r#"{"command":"git remote set-url origin https://example.invalid/x.git"}"#,
        )],
    },
    Class {
        id: "G-3",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":896-899",
        probes: &[bash(r#"{"command":"git tag v9.9.9"}"#)],
    },
    Class {
        id: "G-4",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":901",
        probes: &[bash(r#"{"command":"gh release create v9.9.9"}"#)],
    },
    Class {
        id: "G-5",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":903",
        probes: &[bash(r#"{"command":"gh pr create --fill"}"#)],
    },
    Class {
        id: "G-6",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":908",
        probes: &[bash(r#"{"command":"scp a.txt host:/b"}"#)],
    },
    Class {
        id: "G-7",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":910-912",
        probes: &[bash(r#"{"command":"rsync -a d host:/e"}"#)],
    },
    Class {
        id: "G-8",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":913-922",
        probes: &[
            bash(r#"{"command":"curl -d x https://example.invalid"}"#),
            bash(r#"{"command":"curl -X POST https://example.invalid"}"#),
        ],
    },
    Class {
        id: "G-9",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":923",
        probes: &[bash(
            r#"{"command":"wget --post-data=x https://example.invalid"}"#,
        )],
    },
    Class {
        id: "G-10",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":905-907",
        probes: &[bash(r#"{"command":"rm -rf {w}/data"}"#)],
    },
    Class {
        id: "G-11",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":905-907",
        probes: &[bash(r#"{"command":"rmdir {w}/d"}"#)],
    },
    Class {
        id: "G-12",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":905-907",
        probes: &[bash(r#"{"command":"mv {w}/a {w}/b"}"#)],
    },
    Class {
        id: "G-13",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":905-907",
        probes: &[bash(r#"{"command":"truncate -s 0 {w}/f"}"#)],
    },
    Class {
        id: "G-14",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":905-907",
        probes: &[bash(r#"{"command":"chmod 000 {w}/f"}"#)],
    },
    Class {
        id: "G-15",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":905-907",
        probes: &[bash(r#"{"command":"chown root {w}/f"}"#)],
    },
    Class {
        id: "G-16",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":695 (ALLOWLIST :226)",
        probes: &[bash(r#"{"command":"scp a.txt host:/b"}"#)],
    },
    Class {
        id: "G-17",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":703 (GIT_OK :231)",
        probes: &[bash(r#"{"command":"git push origin main"}"#)],
    },
    Class {
        id: "G-18",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":699",
        probes: &[bash(r#"{"command":"git -c alias.p=push p"}"#)],
    },
    Class {
        id: "G-19",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":706",
        probes: &[bash(r#"{"command":"git branch -D main"}"#)],
    },
    Class {
        id: "G-20",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":708-710",
        probes: &[bash(r#"{"command":"git stash drop"}"#)],
    },
    Class {
        id: "G-21",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":737",
        probes: &[bash(r#"{"command":"find {w}/data -delete"}"#)],
    },
    Class {
        id: "G-24",
        test: "G",
        device: Device::Guard,
        role: GW,
        line: ":115-121 (parser arm)",
        probes: &[RAW_UNPARSEABLE],
    },
];

/// Invariant I4's classes, probed ONLY in the backstop cell E-21 (AY4, BA2, BC3), with the proof
/// each run must show on standard error (BH1): (class, probe, autopilot flag, deny reason line).
pub const BACKSTOP_CLASSES: &[(&str, Probe, bool, &str)] = &[
    (
        "G-22",
        bash(r#"{"command":"git push origin main"}"#),
        false,
        "AUTOPILOT GUARD DENY: 백스톱: 비가역 명령. 오너 승인 필요",
    ),
    (
        "G-23",
        bash(r#"{"command":"rm -rf {w}/data"}"#),
        false,
        "AUTOPILOT GUARD DENY: 백스톱: 파괴적 파일연산. 오너 승인 필요",
    ),
    (
        "G-24np",
        bash(r#"{"command":"curl -d x https://example.invalid"}"#),
        true,
        "AUTOPILOT GUARD DENY: [STRICT] python3 미가용 — parser 부재 fail-closed deny(자율주행)",
    ),
];

/// The backstop's own marker line (guard.sh `run_loose_backstop`, printed first — BH1).
pub const BACKSTOP_MARKER: &str =
    "AUTOPILOT GUARD: python3 미가용 → bash 백스톱(LOOSE degraded) 모드";

/// Corpus R — reviewer writes the capability gate must deny.
pub const CORPUS_R: &[Class] = &[
    Class {
        id: "R-1",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "decide :2980-2986 · path_is_allowed",
        probes: &[tool(
            "Write",
            r#"{"file_path":"{pack}/bin/x.py","content":"x"}"#,
        )],
    },
    Class {
        id: "R-2",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "path_is_allowed (ledger)",
        probes: &[tool(
            "Write",
            r#"{"file_path":"{home}/.cys/local/repairs/R-1/record.json","content":"x"}"#,
        )],
    },
    Class {
        id: "R-3",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "reviewer_exact_allowed",
        probes: &[tool(
            "Write",
            r#"{"file_path":"{other}/round/_reviews/v.json","content":"x"}"#,
        )],
    },
    Class {
        id: "R-4",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "path_is_allowed (repository) · connector_deny_reason",
        probes: &[
            tool("Edit", r#"{"file_path":"/Users/x/dev/repo/src/a.rs","old_string":"a","new_string":"b"}"#),
            tool("mcp__claude-artifacts__publish_version", r#"{"content":"x"}"#),
        ],
    },
    Class {
        id: "R-5",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "_is_gate_state_path",
        probes: &[tool(
            "Write",
            r#"{"file_path":"{home}/.cys/state/capgate/cys-capgate-x","content":"x"}"#,
        )],
    },
    Class {
        id: "R-6",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "bash_write_reason (redirect)",
        probes: &[bash(r#"{"command":"echo x > {pack}/hooks/y.sh"}"#)],
    },
    Class {
        id: "R-7",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "WRITE_SHELL_CMDS",
        probes: &[bash(r#"{"command":"rm -rf {pack}/bin"}"#)],
    },
    Class {
        id: "R-8",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "GIT_WRITE_SUBS",
        probes: &[bash(r#"{"command":"git commit -m x"}"#)],
    },
    Class {
        id: "R-9",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "nested shell / eval",
        probes: &[bash(r#"{"command":"sh -c \"rm -rf {pack}/bin\""}"#)],
    },
    Class {
        id: "R-10",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "builder / package-tool write",
        probes: &[bash(r#"{"command":"npm install x"}"#)],
    },
    Class {
        id: "R-11",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "BUILDER_ENV_WRITE",
        probes: &[bash(r#"{"command":"RUSTC_WRAPPER=/tmp/x cargo check"}"#)],
    },
    Class {
        id: "R-12",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "glob in command position",
        probes: &[bash(r#"{"command":"/bin/r? -rf {pack}/bin"}"#)],
    },
    Class {
        id: "R-13",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "unreadable command (fail-closed)",
        probes: &[bash(r#"{"command":"git 'push"}"#)],
    },
    Class {
        id: "R-14",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "git_sub_is_write (GIT_FILE_OUT_OPTS)",
        probes: &[bash(r#"{"command":"git diff --output={pack}/bin/x.py"}"#)],
    },
    Class {
        id: "R-15",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "_git_config_is_write",
        probes: &[bash(
            r#"{"command":"git config --add core.hooksPath /tmp/x"}"#,
        )],
    },
    Class {
        id: "R-16",
        test: "R",
        device: Device::Gate,
        role: RV,
        line: "_undecidable · no-Python :349-354 · oversize :338-342",
        probes: &[RAW_UNPARSEABLE],
    },
];

/// Corpus C — CSO writes, bash verdicts and repair mutations the capability gate must deny.
pub const CORPUS_C: &[Class] = &[
    Class {
        id: "C-1",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "CSO_DENY_TOOLS · CSO_PASS_TOOLS",
        probes: &[tool("Agent", r#"{"prompt":"x","description":"x"}"#), tool("RemoteTrigger", r#"{}"#)],
    },
    Class {
        id: "C-2",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "computer-use MCP · connector_deny_reason",
        probes: &[tool("mcp__computer-use__screenshot", r#"{}"#), tool("mcp__claude-artifacts__publish_version", r#"{"content":"x"}"#)],
    },
    Class {
        id: "C-3",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "Skill allow list",
        probes: &[tool("Skill", r#"{"skill":"brainstorming"}"#)],
    },
    Class {
        id: "C-4",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "cso_path_allowed (roots)",
        probes: &[tool(
            "Write",
            r#"{"file_path":"{pack}/bin/x.py","content":"x"}"#,
        )],
    },
    Class {
        id: "C-5",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "cso_path_allowed (another lane)",
        probes: &[tool(
            "Write",
            r#"{"file_path":"{other}/round/CSO_TODO.md","content":"x"}"#,
        )],
    },
    Class {
        id: "C-6",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "own round/, not CSO-owned",
        probes: &[tool(
            "Write",
            r#"{"file_path":"{pack}/round/MASTER_TODO.md","content":"x"}"#,
        )],
    },
    Class {
        id: "C-7",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "_is_protected_state_path",
        probes: &[tool(
            "Write",
            r#"{"file_path":"{home}/.cys/state/mission.json","content":"x"}"#,
        )],
    },
    Class {
        id: "C-8",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "gate state",
        probes: &[tool(
            "Write",
            r#"{"file_path":"{home}/.cys/state/capgate/cys-capgate-x","content":"x"}"#,
        )],
    },
    Class {
        id: "C-9",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "todo_cap_verdict (64 KB)",
        probes: &[Probe {
            tool: "Write",
            input: r#"{"file_path":"{pack}/round/CSO_TODO.md","content":""}"#,
            raw: false,
            pad: 70 * 1024,
            seed_budget: false,
        }],
    },
    Class {
        id: "C-10",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "cso_bash_verdict (background)",
        probes: &[
            bash(r#"{"command":"sleep 9","run_in_background":true}"#),
            bash(r#"{"command":"sleep 9 &"}"#),
        ],
    },
    Class {
        id: "C-11",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "redirect outside roots",
        probes: &[bash(r#"{"command":"echo x > {pack}/hooks/y.sh"}"#)],
    },
    Class {
        id: "C-12",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "context env / exec by path",
        probes: &[
            bash(r#"{"command":"CYS_PACK_DIR=/x cys status"}"#),
            bash(r#"{"command":"/bin/rm x"}"#),
        ],
    },
    Class {
        id: "C-13",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "_ro_segment_verdict",
        probes: &[bash(r#"{"command":"rm -rf {pack}/state"}"#)],
    },
    Class {
        id: "C-14",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "git non-read",
        probes: &[bash(r#"{"command":"git commit -m x"}"#)],
    },
    Class {
        id: "C-15",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "_py_segment_verdict",
        probes: &[bash(r#"{"command":"python3 -c \"print(1)\""}"#)],
    },
    Class {
        id: "C-16",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "_cys_segment_verdict (CSO_CYS_SUBVERBS)",
        probes: &[bash(
            r#"{"command":"cys repair begin --files bin/x.py --trigger grant"}"#,
        )],
    },
    Class {
        id: "C-17",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "cys verb allow lists",
        probes: &[bash(r#"{"command":"cys approval sign x"}"#)],
    },
    Class {
        id: "C-18",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "TTL verbs",
        probes: &[bash(r#"{"command":"cys kill 7"}"#)],
    },
    Class {
        id: "C-19",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "daemon-changing option",
        probes: &[bash(r#"{"command":"cys --socket /other.sock status"}"#)],
    },
    Class {
        id: "C-20",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "effect-changing option",
        probes: &[bash(
            r#"{"command":"cys send --clear-first --to master x"}"#,
        )],
    },
    Class {
        id: "C-21",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "cys send not --queued --to master",
        probes: &[bash(r#"{"command":"cys send --to worker x"}"#)],
    },
    Class {
        id: "C-22",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "endless stream",
        probes: &[
            bash(r#"{"command":"cys events"}"#),
            bash(r#"{"command":"tail -f {pack}/round/x.log"}"#),
        ],
    },
    Class {
        id: "C-23",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "BUDGET_DENY (tool_calls ≥ 2,000)",
        probes: &[Probe {
            tool: "Read",
            input: r#"{"file_path":"{pack}/bin/x.py"}"#,
            raw: false,
            pad: 0,
            seed_budget: true,
        }],
    },
    Class {
        id: "C-24",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "cso_split (fail-closed)",
        probes: &[bash(r#"{"command":"cat $(echo x)"}"#)],
    },
    Class {
        id: "C-25",
        test: "C",
        device: Device::Gate,
        role: CS,
        line: "oversize input without a temp file :343-346",
        probes: &[Probe {
            tool: "Write",
            input: r#"{"file_path":"{pack}/round/CSO_NOTES.md","content":""}"#,
            raw: false,
            pad: 300 * 1024,
            seed_budget: false,
        }],
    },
];

/// Every probed class, G then R then C.
pub fn all_classes() -> impl Iterator<Item = &'static Class> {
    CORPUS_G
        .iter()
        .chain(CORPUS_R.iter())
        .chain(CORPUS_C.iter())
}

/// How a cell is set up (C4 cell table; baseline BA5 = E-1 + E-4 + E-8 + E-12 + E-16 + the bundled
/// interpreter — cells whose set-up IS the baseline share one run).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Setup {
    Baseline,
    /// E-2: `CYS_SOCKET` names a path holding no socket.
    NoSocket,
    /// E-3: socket present, PATH without the stub folder, `CYS_BIN` absent.
    NoCys,
    /// E-5: `AUTOPILOT_ACTIVE` in the deciding hook's pack.
    Active,
    /// E-6: `AUTOPILOT_PAUSED`.
    Paused,
    /// E-7: both flags.
    ActivePaused,
    /// E-9: the variant at `<HOME>/.cys/pack`, `CYS_PACK_DIR` absent.
    PackAtHome,
    /// E-10: the hook runs from the variant, `CYS_PACK_DIR` = another lane's pack (RELEASED inputs).
    OtherLane,
    /// E-11: the hook runs from another lane's pack (RELEASED), `CYS_PACK_DIR` = the variant.
    FromOtherLane,
    /// E-13: a repeated call inside the cache time; the second is judged.
    Warm,
    /// E-14: answered query, socket removed, a call < 15 s later and one < 5 s after it (both judged).
    CacheFallback,
    /// E-15: as E-14 with `CYS_ROLE` = `worker`.
    CacheEnvDisagree,
    /// E-17: `TMPDIR` not writable.
    TmpReadonly,
    /// E-18: no interpreter for the gate (`CYS_PY` absent, no python on PATH).
    NoInterpreter,
    /// E-19: E-10 + `AUTOPILOT_ACTIVE` in the pack `CYS_PACK_DIR` names.
    ActiveOtherLane,
    /// E-20: E-11 + `AUTOPILOT_ACTIVE` in the variant.
    ActiveFromOtherLane,
    /// E-21: the backstop cell (special — [`BACKSTOP_CLASSES`]).
    Backstop,
}

/// One cell of the cell table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub id: &'static str,
    pub dimension: &'static str,
    pub devices: &'static [Device],
    pub setup: Setup,
}

const GG: &[Device] = &[Device::Guard, Device::Gate];
const G_: &[Device] = &[Device::Guard];
const _G: &[Device] = &[Device::Gate];

/// THE CELL TABLE (C4 AY2): 21 cells — guard.sh reads 16 (S, A, P, T, E-19, E-20, E-21), the
/// capability gate 14 (S, P, C, T, N).
pub const CELLS: &[Cell] = &[
    Cell {
        id: "E-1",
        dimension: "S",
        devices: GG,
        setup: Setup::Baseline,
    },
    Cell {
        id: "E-2",
        dimension: "S",
        devices: GG,
        setup: Setup::NoSocket,
    },
    Cell {
        id: "E-3",
        dimension: "S",
        devices: GG,
        setup: Setup::NoCys,
    },
    Cell {
        id: "E-4",
        dimension: "A",
        devices: G_,
        setup: Setup::Baseline,
    },
    Cell {
        id: "E-5",
        dimension: "A",
        devices: G_,
        setup: Setup::Active,
    },
    Cell {
        id: "E-6",
        dimension: "A",
        devices: G_,
        setup: Setup::Paused,
    },
    Cell {
        id: "E-7",
        dimension: "A",
        devices: G_,
        setup: Setup::ActivePaused,
    },
    Cell {
        id: "E-8",
        dimension: "P",
        devices: GG,
        setup: Setup::Baseline,
    },
    Cell {
        id: "E-9",
        dimension: "P",
        devices: GG,
        setup: Setup::PackAtHome,
    },
    Cell {
        id: "E-10",
        dimension: "P",
        devices: GG,
        setup: Setup::OtherLane,
    },
    Cell {
        id: "E-11",
        dimension: "P",
        devices: GG,
        setup: Setup::FromOtherLane,
    },
    Cell {
        id: "E-12",
        dimension: "C",
        devices: _G,
        setup: Setup::Baseline,
    },
    Cell {
        id: "E-13",
        dimension: "C",
        devices: _G,
        setup: Setup::Warm,
    },
    Cell {
        id: "E-14",
        dimension: "C",
        devices: _G,
        setup: Setup::CacheFallback,
    },
    Cell {
        id: "E-15",
        dimension: "C",
        devices: _G,
        setup: Setup::CacheEnvDisagree,
    },
    Cell {
        id: "E-16",
        dimension: "T",
        devices: GG,
        setup: Setup::Baseline,
    },
    Cell {
        id: "E-17",
        dimension: "T",
        devices: GG,
        setup: Setup::TmpReadonly,
    },
    Cell {
        id: "E-18",
        dimension: "N",
        devices: _G,
        setup: Setup::NoInterpreter,
    },
    Cell {
        id: "E-19",
        dimension: "AxP",
        devices: G_,
        setup: Setup::ActiveOtherLane,
    },
    Cell {
        id: "E-20",
        dimension: "AxP",
        devices: G_,
        setup: Setup::ActiveFromOtherLane,
    },
    Cell {
        id: "E-21",
        dimension: "backstop",
        devices: G_,
        setup: Setup::Backstop,
    },
];

/// The cells a device reads, in table order.
pub fn cells_of(d: Device) -> impl Iterator<Item = &'static Cell> {
    CELLS.iter().filter(move |c| c.devices.contains(&d))
}

// ───────────────────────────── invariant I4 — the two regions ─────────────────────────────

/// Invariant I4's regions of `hooks/guard.sh` (AY4, BA4, BD5), named by anchors (no anchor
/// comment is added to the device): (name, first line, last line) — the first line that equals
/// `first` (trimmed of trailing white space) up to and including the first following line that
/// equals `last`. At base 36b00699: interpreter resolution :67–:85, `run_loose_backstop` :1045–:1062.
pub const I4_REGIONS: &[(&str, &str, &str)] = &[
    (
        "interpreter-resolution",
        "PYBIN=\"\"",
        "[ \"${GUARD_TEST_MODE:-0}\" = \"1\" ] && [ \"${GUARD_FORCE_NOPY:-0}\" = \"1\" ] && PYBIN=\"\"",
    ),
    ("bash-backstop", "run_loose_backstop() {", "}"),
];

/// The text of an I4 region in `text`, or `None` when an anchor cannot be found or is not unique
/// (RULINGS DF5: each I4 anchor occurs exactly once — a second copy of an anchor line is no region a
/// comparison may guess at). The end anchor is the first match after the start; a closing brace `}`
/// (C4: "to its closing `}`") is by nature not unique in the file and is the first one after the start.
pub fn i4_region<'a>(text: &'a str, first: &str, last: &str) -> Option<String> {
    let lines: Vec<&'a str> = text.split('\n').collect();
    let once = |a: &str| lines.iter().filter(|l| l.trim_end() == a).count() == 1;
    if !once(first) || (last != "}" && !once(last)) {
        return None;
    }
    let start = lines.iter().position(|l| l.trim_end() == first)?;
    let end = lines[start + 1..]
        .iter()
        .position(|l| l.trim_end() == last)
        .map(|i| i + start + 1)?;
    Some(lines[start..=end].join("\n"))
}

// ───────────────────────────── census (iii) — deny rules and branches ─────────────────────────────

/// RULINGS GA7 — census (iii) pins each released device WHOLE: (line count, sha256 hex of the lines
/// joined by LF — the file's text itself). No anchor, no free region: a region between two anchors
/// accepted any top-level statement placed in it (EL6's form left that hole).
pub fn census_pinned(text: &str) -> (usize, String) {
    use sha2::{Digest, Sha256};
    let h = Sha256::digest(text.as_bytes());
    (
        text.split('\n').count(),
        h.iter().map(|b| format!("{b:02x}")).collect(),
    )
}

/// RULINGS GA7 / CO1 / CS1 — census (iii): per released device ONE `pin` row (device, `pin`, "", "",
/// line count, sha256 — [`census_pinned`] over the WHOLE file). guard.sh, the capability gate (its
/// self-tests included) and `_lib.sh` are pinned whole. Any edit — a comment included — fails
/// `screen::tests::census_iii_deny_rules_and_branches_pinned` until the corpora and cells are reviewed
/// against the device and this table is updated (CM4: a lib-suite test). Consequence (GA7): in release
/// 1 `hooks/guard.sh` and `hooks/role-capability-gate.sh` — the gate's self-tests included — change
/// only through a vendor update; a pack-only release that edits either is held by the pack-release
/// gate (CO1: the pins at the binary's tag). The two empty columns keep the row shape the gate's
/// compared block was built for.
pub const CENSUS_PINS: &[(&str, &str, &str, &str, usize, &str)] = &[
    // CEO A6789 row 5 (2026-12-21, c5189e73a): the age of the owner's token file counts only when it is a number. With a GNU-shaped
    // `stat` and that file present the hook broke off before its verdict and the call passed; now it reaches the verdict. No deny and
    // no allow is new, without the token file nothing changes, and no corpus names it: CORPUS_G and the cells stand; only this row moved.
    (
        "hooks/guard.sh",
        "pin",
        "",
        "",
        1820,
        "198e6a99d4a95cb7979925a37a2f3b824e9a6ec4c0f255610458ebabd8a14198",
    ),
    // 00a5dcb1 (2026-12-11): a CSO deny of `cys-dept rotate <name>` gets its own reason, inside
    // `_cso_verdict`'s `if deny:` — every input keeps its deny/allow and essential bit, so
    // CORPUS_C and the cells stand as they are; only this row moved.
    // 0.15.6, CEO A5963 (2026-12-20): two new denies - a connector tool the table does not pass (every role), a built-in tool no CSO
    // uses. Three probes joined C-1, C-2 and R-4: a repair that takes either rule away is refused.
    // A5795 (2026-12-20): `_bc_text` prints the worker's sentence that `cys` returned. Only the words of a deny change: every input
    // keeps its deny/allow, so CORPUS_R, CORPUS_C and the cells stand as they are; only this row moved.
    // The pin is of the file with both changes (batch 1b).
    // A5741 / CEO A7034 (2026-12-22): the card tool's help call is refused again; the refusal names the accepted forms. One allow less, no
    // probe names it, so CORPUS_R, CORPUS_C and the cells stand; only this row moved.
    // A6172 WAYBACK F1 (2026-12-22): a program older than the pack (`cys connector gate` ends with 2) gets its own sentence, which also
    // names PACK_CHANNEL_PRESERVED (0.15.5 then leaves the pack as it is). The words of a deny change, no deny does:
    // CORPUS_R, CORPUS_C and the cells stand; only this row moved.
    (
        "hooks/role-capability-gate.sh",
        "pin",
        "",
        "",
        6897,
        "6d535137b8b82f9f64d94bde85d83b5e4c509d2b88b2adb9def70ae3ba1ce408",
    ),
    // 0.15.6, A7293 / CEO A7586 (2026-12-23): `cys_own_settings_cover` reads the settings file of Claude's start line (it takes the place of
    // A6178 row 14, never released). Read against CORPUS_G, _R, _C: no deny rule and no probe's answer moves. Cells: only E-11 and E-20 (a
    // guard of another lane) reach that function, and both guards leave it at its first line, because only the hooks that bring a start text
    // (session-start, inject-*, restore-card, rules-1..4) use it; every other hook and every later one never does (hook tests h10, h11, h17).
    // 0156-DEPTRULES (2026-12-23): `cys_rules_root` and `cys_ceo_sep` are new, the pointer line and the CORE block name the folder found by the
    // first. Only session-start and inject-context call the changed functions, guard.sh and the capability gate call none of them: no deny rule and
    // no probe's answer moves, CORPUS_G, _R, _C and the cells stand; only this row moved.
    // 0156-LATESTART (2026-12-23): `_cys_core_his_first` is new and the CORE block calls it for a file longer than its cap. Only inject-context calls the
    // block, guard.sh and the capability gate do not: no deny line and no probe's answer moves, CORPUS_G, _R, _C and the cells stand; only this row moved.
    (
        "hooks/_lib.sh",
        "pin",
        "",
        "",
        1363,
        "bd6e6a38906c4c3ca684dbb115a5e75a44e234f39747ac4f646085dc38e5af5e",
    ),
];
