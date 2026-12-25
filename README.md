# cys-terminal

**AI 에이전트 함대를 지휘하는 오케스트레이션 터미널.** macOS · Windows 크로스플랫폼.

터미널 멀티플렉서 + 로컬 데몬 + 관제 대시보드 + 멀티에이전트 운영체계(CYSJavis 팩)가
한 몸입니다. Claude Code·Codex 같은 CLI 에이전트 여러 개를 역할(마스터·워커·CSO·리뷰어)로
나눠 동시에 굴리고, 서로 소켓으로 대화시키고, 비용·컨텍스트·하드웨어를 실시간 관제합니다.

> 이 프로젝트의 코드는 대부분 **사람의 지휘 아래 AI 에이전트들이 작성**했습니다 —
> 커밋 로그의 `Co-Authored-By` 체인이 그 과정의 기록입니다. 이 저장소 자체가
> "AI 함대 오케스트레이션이 실제로 동작한다"는 실증입니다.

**An orchestration terminal for commanding fleets of AI agents.** Cross-platform: macOS & Windows.

A terminal multiplexer, a local daemon, a mission-control dashboard, and a multi-agent
operating system (the CYSJavis pack) in one body. Run several CLI agents (Claude Code,
Codex, …) in parallel under distinct roles — **master, worker, CSO, reviewer** — let them
talk to each other over sockets, and monitor cost, context, and hardware in real time.

> Most of this codebase was **written by AI agents under human direction** — the
> `Co-Authored-By` chain in the commit log is the record of that process. The
> repository itself is a working proof that AI-fleet orchestration is real.

> **최신 판: [v0.15.4](https://github.com/idoforgod/cys-terminal/releases/tag/v0.15.4)** (2026-12-08 KST 공개) —
> 내려받기: [www.cysinsight.com/downloads/](https://www.cysinsight.com/downloads/) ·
> [GitHub Releases](https://github.com/idoforgod/cys-terminal/releases/latest)

*이 문서는 한국어와 영어를 함께 싣습니다 — 각 절에서 한국어가 먼저, 그다음 영어가 옵니다.*

> **Latest release: [v0.15.4](https://github.com/idoforgod/cys-terminal/releases/tag/v0.15.4)** (published 2026-12-08 KST) —
> download: [www.cysinsight.com/downloads/](https://www.cysinsight.com/downloads/) ·
> [GitHub Releases](https://github.com/idoforgod/cys-terminal/releases/latest)

*This document is bilingual — in each section the Korean comes first, then the English.*

## 문서 · Docs

| 문서 | 내용 |
|---|---|
| **[Architecture & Philosophy](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/ARCHITECTURE-AND-PHILOSOPHY.md)** | 설계 철학 10명제·시스템 아키텍처·보안 모델·불변식 |
| **[User Manual](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/USER-MANUAL.md)** | 설치부터 함대 운용, CLI·환경변수·프로토콜 전체 레퍼런스까지 |
| [INSTALL.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/INSTALL.md) · [INSTALL-Windows-KR.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/INSTALL-Windows-KR.md) | 설치 상세 |
| [GUIDE-clean-reset-KR.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/GUIDE-clean-reset-KR.md) | 초보자용 완전 초기화 가이드 (macOS·Windows) |
| [릴리스 노트 0.15.4](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/RELEASE_NOTES_0.15.4.md) | 이 판의 변경과 한계 — **한계를 맨 앞에** 적었습니다 |
| [SECURITY.md](SECURITY.md) · [CONTRIBUTING.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/CONTRIBUTING.md) · [NOTICE.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/NOTICE.md) | 보안 신고 · 기여 · 서드파티 귀속 |

문서 링크는 **v0.15.4 태그**의 파일을 가리킵니다(문서 본문은 한국어).

| Doc | Contents |
|---|---|
| **[Architecture & Philosophy](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/ARCHITECTURE-AND-PHILOSOPHY.md)** | Design theses, system architecture, security model, invariants (Korean) |
| **[User Manual](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/USER-MANUAL.md)** | Install to fleet operations, full CLI/env/protocol reference (Korean) |
| [INSTALL.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/INSTALL.md) · [INSTALL-Windows-KR.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/INSTALL-Windows-KR.md) | Install details (Korean) |
| [GUIDE-clean-reset-KR.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/GUIDE-clean-reset-KR.md) | Beginner's complete-reset guide (macOS · Windows; Korean) |
| [Release notes 0.15.4](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/RELEASE_NOTES_0.15.4.md) | What changed in this release and its limits — **limits come first** (Korean) |
| [SECURITY.md](SECURITY.md) · [CONTRIBUTING.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/CONTRIBUTING.md) · [NOTICE.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/NOTICE.md) | Security reporting · contributing · third-party attribution |

Doc links point to the files at the **v0.15.4 tag**.

## 왜 만들었나 · Why

기존 터미널·멀티플렉서는 "사람이 명령을 치는 곳"입니다. AI 에이전트를 여러 개 띄우면
곧바로 한계가 옵니다 — pane끼리 서로 말을 걸 수 없고, 에이전트가 남긴 고아 서버가 쌓여
시스템이 마비되고, 누가 얼마나 쓰는지 보이지 않습니다. cys-terminal은 그 문제들을
1급 기능으로 해결하기 위해 처음부터 새로 작성한 독자 구현입니다.

그리고 네 번째 문제 — **에이전트들을 어떻게 조직으로 묶을 것인가** — 를 내장 팩
(CYSJavis: 역할별 절대지침 + 결정론 운영 도구)으로 해결합니다.

자원의 벽은 실행 중만이 아니라 **배포·업그레이드 중에도** 다룹니다 — 앱을 새 버전으로
교체하는 순간에도 "정지" 명령을 잃지 않는 것(크로스플랫폼 원자 교체)이 1급 목표입니다.

한 가지 문서 규약: 이 저장소는 개선을 서술할 때 **사용자가 잃는 것을 먼저 고지**합니다
— 마케팅 과장을 금지하고, 실제 코드·릴리스가 뒷받침하는 것만 적는 것이 규약입니다.

Existing terminals and multiplexers are built for humans typing commands. Run several
AI agents in them and you hit real limits fast: panes cannot talk to each other, orphan
servers left behind by agents pile up until the machine chokes, and nobody can see who
is spending what. cys-terminal is an independent, from-scratch implementation that makes
those three problems first-class features.

And a **fourth problem** — *how do you organize the agents into an organization?* — is
solved by a built-in pack (**CYSJavis**: role-based absolute directives + deterministic
operational tools).

The resource wall is handled not only while agents run but **during deploy and upgrade**
too: keeping the "stop" command reachable even at the instant the app is replaced with a
new version (cross-platform atomic swap) is a first-class goal.

One documentation convention: when this repo describes an improvement, it **states what
the user loses first**. Marketing exaggeration is banned — only what actual code and
releases back up gets written down.

## 설계 원칙 (ABSOLUTE) · Design Principles (ABSOLUTE)

1. **양방향 소켓통신** — 단방향 send + capture 폴링을 쓰지 않는다.
   같은 소켓에 물린 모든 pane은 surface ID만 알면 서로에게 능동 push하는 **동등 노드**다.
   `cys send --surface surface:31 "..."` + `send-key Return` → 대상 pane의 **PTY stdin에 직접 주입** → 새 user turn 도착.
   서버→클라이언트 방향은 `cys events` 푸시 스트림(시퀀스 번호·재접속 이어받기).
2. **자원 거버넌스 1급 기능** — 고아 서버 누적 → load 폭주 → 401·hang을 원천 차단하는 완화책 내장.
3. **코어/UI 분리** — 데몬(cysd)은 UI와 무관하게 동작. UI가 hang이어도 소켓 제어 채널은 항상 살아있다(OOB 회생).
4. **fail-closed 서명** — 앱은 Tauri updater 서명, 팩은 minisign(공개키 바이너리 핀).
   검증에 실패하면 설치·전개 자체가 거부된다.
   *자기봉인 불변식* — 서명된 번들은 실행 중 자기 내용을 바꾸지 않는다(번들 `.pyc`
   자기생성 봉인 3층 + 서명 후 개수 대조 게이트).
5. **지침과 기계의 한 몸** — 역할별 절대지침·운영 도구·스킬(CYSJavis 팩)이 터미널과 함께
   빌드·서명·배포되고, 노드 기동 시 자동 주입된다.
6. **수동적 인지 계층(radio)** — 발견 알림과 결정을 물리적으로 분리한다.
   원칙1(능동 push)이 결정·조향 채널이라면, radio는 다중 워커가 병렬로 티켓을 돌 때
   서로의 **발견**을 알리는 수동적 계층이다. 승인·verdict·done 같은 결정 트래픽은
   radio에 싣지 않는다 — 결정의 단일 진실은 여전히 티켓·`gate-status`다.

1. **Bidirectional socket communication** — no one-way send + capture polling.
   Every pane on the same socket is an **equal node** that can actively push to any
   other pane by surface ID: `cys send --surface surface:31 "..."` + `send-key Return`
   injects **directly into the target pane's PTY stdin**, arriving as a new user turn.
   Server→client is the `cys events` push stream (sequence numbers, resume on reconnect).
2. **Resource governance as a first-class feature** — built-in mitigation that stops
   orphan-server accumulation → load explosion → 401/hang at the source.
3. **Core/UI separation** — the daemon (`cysd`) runs independently of any UI. Even if
   the UI hangs, the socket control channel stays alive (out-of-band recovery).
4. **Fail-closed signing** — app binaries are signed for the Tauri updater; the pack is
   signed with minisign (public key pinned in the binary). If verification fails,
   installation/deployment itself is refused. *Self-sealing invariant* — a signed bundle
   never rewrites its own contents at runtime (3-layer `.pyc` self-generation sealing +
   a post-signing count-reconciliation gate).
5. **Directives and machine as one body** — the role-based absolute directives,
   operational tools, and skills (the CYSJavis pack) are built, signed, and shipped
   together with the terminal, and auto-injected when a node boots.
6. **Passive cognition layer (radio)** — discovery notifications and decisions are kept
   physically separate. Principle 1 (active push) is the decision/steering channel;
   radio is the *passive* layer where many workers running tickets in parallel announce
   their **findings** to one another. Decision traffic — approvals, verdicts, done — is
   never carried on radio: the single source of truth for decisions stays the tickets
   and `gate-status`.

## 설치 · Install

**내려받기**: [www.cysinsight.com/downloads/](https://www.cysinsight.com/downloads/) 또는
[GitHub Releases](https://github.com/idoforgod/cys-terminal/releases/latest) — 최신 판은 **v0.15.4** 입니다.
받는 사람은 **데몬을 따로 설치할 필요가 없습니다** — 앱이 자동 기동하고 팩도 자동 설치됩니다.
단 하나의 예외: AI 노드 CLI `claude`(Claude Code)는 동봉되지 않아 별도로 설치합니다
([User Manual §2](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/USER-MANUAL.md)).

| 플랫폼 | 받을 파일 |
|---|---|
| macOS — Apple Silicon (M1 이상) | `cys_0.15.4_aarch64.dmg` |
| macOS — Intel | `cys_0.15.4_x64.dmg` |
| Windows (x64) | `cys_0.15.4_x64-setup.exe` — 설치본 · `cys_0.15.4_x64-setup.zip` — 같은 setup.exe 를 담은 zip(`.exe` 직접 내려받기가 막힐 때) |
| 무결성 | `SHA256SUMS.txt` — 설치 전에 내려받은 파일의 SHA-256 해시와 대조하세요 |

**macOS**
- 내려받은 `.dmg` 를 열고 창의 **“Install cys”** 를 더블클릭하면 설치가 자동으로(원자적으로) 끝납니다 — 도우미가 숨김 스테이징 후 단일 시스템콜(`renamex_np`)로 원자 교체합니다.
  앱을 Applications 폴더로 끌어다 놓는 복사 과정이 없어, “복사 도중 실행”으로 생기던
  “손상되었습니다 / 열 수 없습니다” 경합 오류가 생기지 않습니다. 설치 뒤 Launchpad 또는 응용 프로그램
  폴더에서 cys 를 실행하세요. (이미 설치된 앱 위에 끌어서 덮어쓰는 방식은 권하지 않습니다.)
- 0.15.4 의 macOS DMG 2종은 Developer ID 서명과 Apple 공증(staple)을 거쳤고, 공증된 빌드는 Gatekeeper
  경고 없이 열립니다. 릴리스 전에 “격리(quarantine)를 붙인 사본에 Gatekeeper 실평가”를 하는 출고 게이트를 통과합니다(아래 '보안 모델').
- 외부 터미널에서 `cys` 명령 쓰기(macOS): Control Center 헤더의 **“셸에 cys 설치”** 1클릭(권장 · 관리자 승인 1회 ·
  같은 버튼으로 해제)이거나, GUI 를 못 쓸 때의 수동 심링크 폴백 — [docs/INSTALL.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/INSTALL.md) §B.

**Windows**
- `cys_0.15.4_x64-setup.exe` 를 실행합니다 — 자기완결 설치(데몬·CLI·런타임 동봉), 현재 사용자 설치라 관리자 권한이 필요 없습니다.
- PE 버전 리소스·매니페스트·아이콘을 임베드해 SmartScreen/Defender 마찰을 낮췄습니다.
- ⚠ **코드 서명이 없습니다.** 이 판의 cys 설치 파일과 cys 실행파일은 코드 서명이 없습니다. 스마트 앱 컨트롤이 켜진 PC 에서는
  실행이 막힐 수 있으며, 이 판은 스마트 앱 컨트롤 적용 PC 에서 검증하지 않았습니다.
- ⚠ **실제 Windows PC 확인 전입니다.** 이 판은 실제 Windows PC 에서 설치와 업데이트를 아직 확인하지 못했습니다.
  설치할 때 Windows 가 경고를 띄울 수 있습니다.
- 일부 환경에서 Windows Defender 가 cys 를 오탐해 자동으로 격리하는 경우가 있습니다. 복구 순서(예외 등록 → 복구)는
  [다운로드 페이지의 「Windows Defender 안내」](https://www.cysinsight.com/downloads/)와
  [INSTALL-Windows-KR.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/INSTALL-Windows-KR.md) 「백신(Defender) 격리 복구」에 있습니다.
- 설치기는 PATH 를 건드리지 않습니다. 앱 안 pane 에서는 `cys` 가 바로 동작하고, 앱 밖 터미널에서 쓰려면
  `%LOCALAPPDATA%\cys` 를 PATH 에 직접 추가하거나 전체 경로로 실행하세요.

- 24/365 상시 가동(선택): `cys daemon install` (launchd KeepAlive / 작업 스케줄러).

설치·제거 상세는 [docs/INSTALL.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/INSTALL.md), 사용법 전체는 [User Manual](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/USER-MANUAL.md).

**Download**: [www.cysinsight.com/downloads/](https://www.cysinsight.com/downloads/) or
[GitHub Releases](https://github.com/idoforgod/cys-terminal/releases/latest) — the latest release is **v0.15.4**.
Recipients **do not install a daemon separately** — the app boots it and installs the pack automatically.
One exception: the AI node CLI `claude` (Claude Code) is not bundled; install it separately
([User Manual §2](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/USER-MANUAL.md), Korean).

| Platform | File |
|---|---|
| macOS — Apple Silicon (M1 or later) | `cys_0.15.4_aarch64.dmg` |
| macOS — Intel | `cys_0.15.4_x64.dmg` |
| Windows (x64) | `cys_0.15.4_x64-setup.exe` — installer · `cys_0.15.4_x64-setup.zip` — the same setup.exe in a zip (for when a direct `.exe` download is blocked) |
| Integrity | `SHA256SUMS.txt` — compare the SHA-256 of the downloaded file against it before installing |

**macOS**
- Open the downloaded `.dmg` and double-click **“Install cys”** in the window: the install finishes automatically
  (atomically) — the helper stages the app hidden, then swaps it into place with a single system call (`renamex_np`). There is no step of dragging the app into the Applications folder, so the
  “damaged / cannot be opened” race that came from running a half-copied app cannot occur. After installing, start
  cys from Launchpad or the Applications folder. (Overwriting an installed app by dragging is not recommended.)
- The two macOS DMGs of 0.15.4 are Developer-ID-signed and Apple-notarized (stapled); a notarized build opens without a
  Gatekeeper warning. Before release they pass an exit gate that runs “a real Gatekeeper evaluation on a copy with the
  quarantine attribute attached” (see 'Security model' below).
- Using `cys` from an external terminal (macOS): one click on **“셸에 cys 설치”** (Install cys into the shell) in the
  Control Center header — recommended, one admin prompt, the same button uninstalls it — or the manual symlink
  fallback when the GUI is unavailable: [docs/INSTALL.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/INSTALL.md) §B (Korean).

**Windows**
- Run `cys_0.15.4_x64-setup.exe` — a self-contained install (daemon, CLI and runtime bundled); it installs for the
  current user, so no administrator rights are needed.
- PE version resource, manifest and icon are embedded to reduce SmartScreen/Defender friction.
- ⚠ **Not code-signed.** This release's cys installer and cys executables are not code-signed. They may be blocked on PCs
  with Smart App Control on, and this release was not verified on a Smart App Control PC.
- ⚠ **Not yet checked on a real Windows PC.** This release's installation and update have not been checked on a real
  Windows PC yet. Windows may show a warning when you install.
- In some environments Windows Defender falsely detects cys and quarantines it automatically. The recovery order
  (register the exclusion first, then restore) is in the
  [“Windows Defender” section of the download page](https://www.cysinsight.com/downloads/) and in
  [INSTALL-Windows-KR.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/INSTALL-Windows-KR.md) (“recovering from Defender quarantine”; Korean).
- The installer does not touch PATH. Inside an app pane `cys` works immediately; to use it from a terminal outside the
  app, add `%LOCALAPPDATA%\cys` to PATH yourself or run it by full path.

- Optional 24/365 always-on: `cys daemon install` (launchd KeepAlive / Task Scheduler).

Install/uninstall details: [docs/INSTALL.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/INSTALL.md) (Korean). Full usage: [User Manual](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/USER-MANUAL.md) (Korean).

## 이번 판 (0.15.4) · What's in 0.15.4

- **좌석의 “일하는 중” 표시.** `org.status` 의 좌석 행에 `turn_running` · `turn_source` · `display_activity` 가 더해졌습니다.
  `turn_running` 은 표본으로 본 값입니다: `false` 는 턴이 시작된 뒤 최대 6초까지 늦을 수 있고, 6초 동안 새 관측이 없으면 `null`(알 수 없음)이며,
  `false` 가 좌석이 조용하다는 보증은 아닙니다.
- **오너 호출 기록.** 부서장이나 본부 대표(`master` 좌석)가 오너의 결정을 기다릴 때 쓰는 새 명령 `cys owner-need`(`open` · `list` · `close`).
  기록은 앱의 승인 Feed 에 읽기 전용 카드(“오너가 필요합니다”)로 보이고, 좌석 목록에 `needs_owner` 항목이 더해집니다.
- **업데이트는 새 판에서 빠진 파일을 지우거나 옮기지 않습니다**(0.15.3 에서 하던 그 정리를 껐습니다).
- 부서의 수리 승인 카드가 피드에 그려지고, 복원이 끝났을 때의 알림은 앱이 잰 것만 말합니다.

이 판에 **없는** 것과 한계는 [릴리스 노트](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/RELEASE_NOTES_0.15.4.md) 맨 앞과 아래 '알려진 한계'에 있습니다.

- **A seat's “is working” indicator.** The seat rows of `org.status` gain `turn_running`, `turn_source` and `display_activity`.
  `turn_running` is a sampled value: `false` can lag up to 6 seconds after a turn starts, it is `null` (unknown) when there has
  been no new observation for 6 seconds, and `false` is not a guarantee that the seat is quiet.
- **Owner-need records.** A new command, `cys owner-need` (`open` · `list` · `close`), for when a department head or the HQ
  representative (the `master` seat) cannot go on without the owner's decision. A record shows in the app's approval Feed as a
  read-only card (“오너가 필요합니다” — the owner is needed), and the seat list gains a `needs_owner` entry.
- **An update no longer deletes or moves files that the new release dropped** (the clean-up that 0.15.3 did is switched off).
- A department's repair-approval cards are now drawn in the Feed, and the notice at the end of a restore says only what the app measured.

What this release does **not** have, and its limits, are at the very top of the
[release notes](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/RELEASE_NOTES_0.15.4.md) (Korean) and in 'Known limitations' below.

## 빠른 시작 · Quick Start

```bash
cys identify                                  # 내 surface 주소 확인
cys launch-agent --role worker --agent claude # 역할 노드 기동(절대지침 자동 주입)
cys send --to worker "상태 보고해줘"            # 역할 주소로 push
cys send-key --to worker Return               # 전송 확정
cys status --json                             # 전 노드 1콜 스냅샷
cys events --reconnect                        # 이벤트 푸시 구독 (폴링 대체)
cys run -- python -m http.server              # 생명주기 관리되는 스코프드 실행
cys boot                                      # 표준 노드 세트 일괄 기동(설치된 CLI 자동 감지)
```

```bash
cys identify                                  # who am I (surface address)
cys launch-agent --role worker --agent claude # boot a role node (directives auto-injected)
cys send --to worker "status report, please"  # push by role address
cys send-key --to worker Return               # confirm submission
cys status --json                             # one-call fleet snapshot
cys events --reconnect                        # push event stream (replaces polling)
cys run -- python -m http.server              # lifecycle-managed scoped execution
cys boot                                      # boot the standard node set (auto-detects installed CLIs)
```

## 구조 · Architecture

```
cys.app  Tauri 데스크톱 앱: 터미널 UI(xterm.js, TUI 위에서도 휠 스크롤·드래그 선택·복사
         기본 복원) + Control Center — 데몬의 thin client
cysd     헤드리스 코어 데몬: NDJSON 소켓 서버(UDS / win named pipe), PTY(portable-pty:
         macOS openpty·Windows ConPTY), vt100 화면 재구성, 이벤트 버스, watchdog,
         프로세스 원장, 사용량/비용 수집기, 영속 분석(SQLite), 스케줄러
cys      CLI: pane 안의 AI가 쓰는 동등 노드 클라이언트 (수십 종 서브커맨드 — `cys actions`로 열람)
pack     cysjavis-pack/: 지침 문서 14·결정론 도구 90+·훅 25+·스킬 109·스키마 4
         (빌드 시 임베드 · minisign 서명 배포 · 사용자 수정 파일 불가침)
```

모든 pane 프로세스에 `CYS_SURFACE_ID`·`CYS_SURFACE_REF`·`CYS_SOCKET` 자동 주입 —
pane 안의 AI는 `cys identify`로 자기 주소를 즉시 안다. PTY는 데몬 소유라서 앱을
재시작·재설치·업데이트해도 세션은 살아 있다(재attach).

(0.15.4 태그에서 센 값: `directives/` 14파일 · `bin/*.py` 114 · `skills/` 109 · `schemas/` 4 — 도구·훅 수는 하한입니다.)

```
cys.app  Tauri desktop app: terminal UI (xterm.js — wheel scroll, drag-select, copy
         restored even over a TUI) + Control Center — a thin client of the daemon
cysd     headless core daemon: NDJSON socket server (UDS / Windows named pipe),
         PTY (portable-pty: openpty / ConPTY), vt100 screen reconstruction, event bus,
         watchdog, process ledger, usage/cost collectors, persistent analytics (SQLite),
         scheduler
cys      CLI: the equal-node client used by the AI inside each pane
pack     cysjavis-pack/: 14 directive documents · 90+ deterministic tools · 25+ hooks ·
         109 skills · 4 schemas (embedded at build, minisign-signed at distribution,
         user-modified files treated as inviolable)
```

Every pane process gets `CYS_SURFACE_ID`, `CYS_SURFACE_REF`, and `CYS_SOCKET` injected
automatically — the AI inside a pane learns its own address instantly via `cys identify`.
The PTY is owned by the daemon, so sessions survive app restart, reinstall, and update
(re-attach).

(Counted at the 0.15.4 tag: 14 files in `directives/` · 114 `bin/*.py` · 109 in `skills/` · 4 in `schemas/` — tool and hook counts are lower bounds.)

## CYSJavis 팩 — 내장 멀티에이전트 운영체계 · CYSJavis Pack — the built-in multi-agent OS

터미널을 설치하고 AI CLI를 연결하면 **master–worker–CSO–reviewer 멀티에이전트 운영체계**가
바로 구동됩니다. 시스템은 3층입니다:

| 층 | 내용 | 출처 |
|---|---|---|
| 코어 (기계 기능) | 양방향 소켓·승인 Feed·watchdog/원장·이벤트 push·세션 영속 | cys-terminal 코어 |
| CYSJavis 팩 | 역할별 절대지침·결정론 운영 도구·훅·스킬 | `cys init-pack` |
| 개인 층 | soul.md(우선순위·금지선)·장기기억 | **사용자가 사용하며 축적** |

네 역할은 구별됩니다: **master** 는 결정·감독, **worker** 는 구현, **CSO** 는 시스템·자원 사안의 1차 대응이고, 이종 **리뷰어** 둘은 검증·반박을 맡습니다(워커가 아니라 마스터 전속의 검증·적대 리뷰어입니다).

**마스터 선언 위계 폴백** — 오너가 친 "너는 마스터다" 한 문장으로 5노드 팀이 자동
기동하고(부트/착수 분리), **2번째 선언은 충돌(거부)이 아니라 새 부서를 자동 생성**하며
첫 부서 생성 시 기존 마스터가 CEO로 자동 승격됩니다. 부서 생성 경로가 GUI 버튼 외에
'선언 경로'로 확장된 것입니다. 단, 에이전트가 배달·실행한 선언은 machine-origin 게이트로
이 폴백이 적용되지 않습니다(사람 채널에서만).

soul.md와 memory/는 **의도적으로 비어 있는 골격**입니다 — "운영 취향과 장기기억은 빌려
쓰는 것이 아니라 사용자 자신이 채워가는 것"이라는 설계 철학입니다. 자율주행(승인된 로드맵
자율 완주)은 오너가 soul.md에 명시적으로 부여할 때만 켜지며, **오너의 어떤 입력이든
즉시 일시정지시키는 kill-switch**가 최우선입니다. 대칭으로, 자율 착수의 **시작 권한도
오너 채널에서만** 나옵니다 — 큐에 미완 작업이 있어도 임무가 지정되지 않으면 보고 후
정지하는 **임무 게이트**가 kill-switch의 반대편(착수 게이트)을 지킵니다.

상세: [Architecture & Philosophy](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/ARCHITECTURE-AND-PHILOSOPHY.md) §2–4,
운용법: [User Manual](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/USER-MANUAL.md) §12.

Install the terminal and connect an AI CLI, and a **master–worker–CSO–reviewer
multi-agent operating system** comes online. The system has three layers:

| Layer | Contents | Source |
|---|---|---|
| Core (machine functions) | Bidirectional sockets · approval Feed · watchdog/ledger · event push · session persistence | cys-terminal core |
| CYSJavis pack | Role-based absolute directives · deterministic operational tools · hooks · skills | `cys init-pack` |
| Personal layer | `soul.md` (priorities/red-lines) · long-term memory | **accumulated by you as you use it** |

The four roles are distinct: **master** decides and supervises, **worker** implements,
the **CSO** is the first responder for system/resource matters, and two heterogeneous
**reviewers** verify and rebut (they are not workers — they are the master's dedicated
verification/adversary reviewers).

**Master-declaration hierarchy fallback** — the owner's single sentence "you are the
master" auto-boots a 5-node team (boot and task-start are separated). A **second
declaration is not a conflict (rejected) but auto-creates a new department**, and on the
first department the existing master is auto-promoted to CEO. The department-creation
path is thus extended beyond the GUI button to a "declaration path." A declaration
*delivered or executed by an agent*, however, is stopped by a machine-origin gate and
does not trigger this fallback (human channel only).

`soul.md` and `memory/` ship as **intentionally empty skeletons** — the design belief is
that operating taste and long-term memory are not borrowed but filled in by the user.
Autonomous piloting (running an approved roadmap to completion unattended) turns on only
when the owner grants it explicitly in `soul.md`, and a **kill-switch that instantly
pauses on any owner input** has top priority. Symmetrically, the **authority to start**
an autonomous run comes **only from the owner channel** — even with unfinished work in
the queue, if no mission is assigned, a **mission gate** reports and halts, guarding the
start side opposite the kill-switch.

Details: [Architecture & Philosophy](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/ARCHITECTURE-AND-PHILOSOPHY.md) §2–4; operations:
[User Manual](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/USER-MANUAL.md) §12.

## 세 가지 사용 구성 비교 — 온보딩 없이도 무엇을 얻는가 · What you get — three configurations compared

cys-terminal은 자비스 온보딩 없이 **그냥 claude만 연결해도** 전통 터미널과 다른 경험을 제공합니다.
세 구성을 33항목 × 6영역으로 비교한 결과입니다 (신선 기계 E2E 실측 골격 + 배포 코드 v0.14.x 라인 추적·팩 수치 재측정 기반):

- **①** 전통 터미널(iTerm 등) + claude CLI
- **②** cys-terminal + 순정 claude (자비스 온보딩 없이 일상 사용)
- **③** cys-terminal + 자비스 온보딩 ("너는 마스터다" 선언 → 5노드 풀 시스템, **기준**)

기호: **✕** 없음/불가 · **△** 부분/조건부 · **○** 제공 · **◎** 강화 체계 · **[실측]** 신선 기계 E2E 직접 확인

### A. 설치·시작 경험

| 항목 | ① 전통 터미널 + claude | ② cys + 순정 claude | ③ cys + 자비스 (기준) |
|---|---|---|---|
| 자동 배치 | ✕ | ○ 전 스킬 세트(팩 570+파일)+격리 config [실측] | ○ 동일 + preflight 전체 배선 |
| 개인 `~/.claude` 보호 | — (직접 사용) | ○ 불가침 [실측] | △ base 온보딩 시 계장 가능 |
| Claude 첫기동 게이트 | △ 5단 다이얼로그 1회 | △ 동일 — 첫 스킬런 막힘(F1) [실측] | △ 동일 함정 |
| 로그인 | △ 1회 | △ 격리 config 별도 1회(F2) [실측] | △ 프로필별 각 1회 |
| 온보딩 절차 | ✕ | ✕ 즉시 사용 (승격 문만 대기) | ○ 선언 → 5노드 부트 |

### B. 세션 컨텍스트 — claude가 알고 시작하는 것

| 항목 | ① 전통 터미널 | ② cys + 순정 | ③ cys + 자비스 |
|---|---|---|---|
| 자동 주입 지침 | ✕ | ○ cys 치트시트+4대 지침+품질 게이트 | ◎ 디렉티브+soul 전문 |
| 시작 주입량 | 0 | ~1.4KB [실측] | ~134KB [실측] |
| 등록 훅 수 | 0 | 2개 [실측] | 10개+ [실측] |
| 권한 모드 | 사용자 선택 | 사용자 선택 | bypass + role-capability-gate(역할이 있는 Claude 좌석) |

### C. 에이전트 능력 — claude가 할 수 있는 것

| 항목 | ① 전통 터미널 | ② cys + 순정 | ③ cys + 자비스 |
|---|---|---|---|
| 타 pane 관측 | ✕ 서로 존재 모름 | ○ `cys list`·`read-screen` 자발 사용 실증 [실측] | ◎ 능동 모니터링 체계 |
| pane 간 메시지 | ✕ | ○ `cys send --surface` 자발 사용 실증 [실측] | ◎ 역할 주소·양방향 소켓 |
| GUI 승인 요청 | ✕ 터미널 프롬프트뿐 | ○ `cys feed push --wait` | ◎ 승인 자동화 체계 |
| 이벤트 push 구독 | ✕ 폴링뿐 | ○ `cys events` | ◎ EVT v1 계약 12종 |
| 서버 생명주기 | ✕ 수동 | ○ `cys run` | ◎ + 사전 자원 게이트 |
| 예약·웨이크업 | ✕ OS cron 수동 | ○ `cys schedule` | ◎ 자율주행 웨이크업 |
| 역할 주소 통신 | — | ✕ | ○ master·cso·worker·reviewer |

### D. 환경 서비스 — 데몬이 묻지 않고 주는 것

| 항목 | ① 전통 터미널 | ② cys + 순정 | ③ cys + 자비스 |
|---|---|---|---|
| 컨텍스트% 관측 | ✕ | ○ usage-register 자동 [실측] | ◎ + 60% /clear 관리 |
| 폭주·중복 서버 감지 | ✕ | ○ watchdog 전 surface | ◎ + 착수 전 게이트 |
| 크래시·좀비 감지 | ✕ | ○ 자동 | ◎ + 노드 복구 |
| pane 영속·복원 | △ 앱에 따라 | ○ phoenix [실측] | ◎ + 3층 복원 체계 |
| 부서·워크스페이스 GUI | ✕ | ○ | ◎ 조직 단위 운영 |
| 무중단 업데이트 | — | ○ | ○ |

### E. 스킬·지식 자산

| 항목 | ① 전통 터미널 | ② cys + 순정 | ③ cys + 자비스 |
|---|---|---|---|
| 스킬 보유 | ✕ 수동 설치 | ○ 114+종 + 보드 6종 [실측] | ◎ + 프로필 설치·role 주입 |
| 스킬 실행 | ✕ 수동 호출 | ○ 보드 → 75초 완주 [실측] | ◎ + 티켓·게이트·검증 |
| MCP 등록 | ✕ 수동 | ✕ | ○ 자동 (serena·nlm) |
| 장기기억 | ✕ | ✕ | ○ javis_memory + 훅 |
| 오너 SOT 연동 | ✕ | ✕ | ○ NotebookLM 의무 |

### F. 조직·자율성 — 자비스 온보딩의 고유 가치

| 항목 | ① 전통 터미널 | ② cys + 순정 | ③ cys + 자비스 |
|---|---|---|---|
| 팀 구성 | ✕ | ✕ (선언 1문장 승격 가능) | ○ 5노드 자동 + 부서 자동 기동(2번째 선언) |
| 위임·검증 루프 | ✕ | ✕ | ○ 티켓·리뷰어·RSI·eval |
| 노드 간 발견 공유(radio) | ✕ | ✕ | ○ 병렬 티켓 발견 채널(결정 트래픽 제외) |
| 세션 간 작업 복원 | ✕ | △ pane 수준만 | ○ SESSION_STATE·RECOVERY |
| 자율주행 | ✕ | ✕ | ○ 4자 수렴·denylist 경계 |
| 안전 게이트 | △ Claude 기본 | △ 기본 (+실행물만 워커 규율) | ◎ role-capability-gate·grill |
| 진행 보고·관제 | ✕ | ✕ | ○ report·HUD·Feed |

> **F1** = Claude Code 자체 첫기동 다이얼로그 5단(Enter→보안 노트→터미널 설정→폴더 신뢰→bypass 경고)에서
> 최초 1회 사람 통과 필요. **F2** = 격리 config는 Keychain 자격증명이 config 경로별로 분리되어
> (`Claude Code-credentials-<sha256(경로)[:8]>`) 자체 `/login` 1회 필요.

**한 줄 독법** — ①→②는 **설치만으로 생기는 격차**(관측·통신·보호·스킬: 전통 터미널엔 범주 자체가 없음),
②→③은 **조직·기억·자율성의 격차**(자비스 고유 가치, F영역). ②의 실질 마찰은 1회성 게이트 2개(F1·F2)뿐이며,
②에서 ③으로는 **"너는 마스터다" 선언 한 문장**으로 승격됩니다.

> 위 수치는 머리말대로 v0.14.x 라인 기준의 실측입니다. 0.15.4 태그의 팩은 스킬 디렉터리 109개입니다(0.15.3 에서 유료 공급사 스킬 6개를 팩에서 뺐습니다).

cys-terminal is different from a traditional terminal **even if you just connect plain
`claude`** with no Jarvis onboarding. Three configurations were compared across
33 items × 6 areas (fresh-machine E2E measurement skeleton + v0.14.x release-code
tracing + pack-number re-measurement):

- **①** Traditional terminal (iTerm, …) + claude CLI
- **②** cys-terminal + plain claude (everyday use, no Jarvis onboarding)
- **③** cys-terminal + Jarvis onboarding ("you are the master" → 5-node full system, **the baseline**)

**Symbols**: **✕** none / impossible · **△** partial / conditional · **○** provided · **◎** reinforced system · **[measured]** confirmed directly in the fresh-machine E2E

### A. Install & first-start experience

| Item | ① Traditional terminal + claude | ② cys + plain claude | ③ cys + Jarvis (baseline) |
|---|---|---|---|
| Auto-deployment | ✕ | ○ the full skill set (570+ pack files) + isolated config [measured] | ○ same + full preflight wiring |
| Protects your personal `~/.claude` | — (used directly) | ○ left untouched [measured] | △ can be instrumented during base onboarding |
| Claude first-run gate | △ 5-step dialog, once | △ same — the first skill run is blocked (F1) [measured] | △ same trap |
| Login | △ once | △ once more for the isolated config (F2) [measured] | △ once per profile |
| Onboarding procedure | ✕ | ✕ use right away (only the promotion sentence waits) | ○ declaration → 5-node boot |

### B. Session context — what claude knows when it starts

| Item | ① Traditional terminal | ② cys + plain | ③ cys + Jarvis |
|---|---|---|---|
| Auto-injected instructions | ✕ | ○ cys cheat sheet + the 4 core guidelines + quality gate | ◎ directives + the full soul |
| Startup injection size | 0 | ~1.4KB [measured] | ~134KB [measured] |
| Registered hooks | 0 | 2 [measured] | 10+ [measured] |
| Permission mode | user's choice | user's choice | bypass + role-capability-gate (Claude seats with a role) |

### C. Agent capabilities — what claude can do

| Item | ① Traditional terminal | ② cys + plain | ③ cys + Jarvis |
|---|---|---|---|
| Observing other panes | ✕ they do not know each other | ○ voluntary use of `cys list` · `read-screen` demonstrated [measured] | ◎ active monitoring system |
| Messages between panes | ✕ | ○ voluntary use of `cys send --surface` demonstrated [measured] | ◎ role addresses · bidirectional socket |
| GUI approval request | ✕ terminal prompt only | ○ `cys feed push --wait` | ◎ approval-automation system |
| Event push subscription | ✕ polling only | ○ `cys events` | ◎ EVT v1 contract, 12 kinds |
| Server lifecycle | ✕ manual | ○ `cys run` | ◎ + pre-start resource gate |
| Scheduling · wake-up | ✕ manual OS cron | ○ `cys schedule` | ◎ autonomous-pilot wake-up |
| Role-address communication | — | ✕ | ○ master · cso · worker · reviewer |

### D. Environment services — what the daemon gives without being asked

| Item | ① Traditional terminal | ② cys + plain | ③ cys + Jarvis |
|---|---|---|---|
| Context-% observation | ✕ | ○ automatic usage-register [measured] | ◎ + 60% /clear management |
| Runaway · duplicate server detection | ✕ | ○ watchdog on every surface | ◎ + pre-start gate |
| Crash · zombie detection | ✕ | ○ automatic | ◎ + node recovery |
| Pane persistence · restore | △ depends on the app | ○ phoenix [measured] | ◎ + 3-layer restore system |
| Department · workspace GUI | ✕ | ○ | ◎ organization-level operation |
| Zero-downtime update | — | ○ | ○ |

### E. Skills · knowledge assets

| Item | ① Traditional terminal | ② cys + plain | ③ cys + Jarvis |
|---|---|---|---|
| Skills held | ✕ manual install | ○ 114+ skills + 6 boards [measured] | ◎ + profile install · role injection |
| Skill execution | ✕ manual invocation | ○ board → completes in 75 s [measured] | ◎ + tickets · gates · verification |
| MCP registration | ✕ manual | ✕ | ○ automatic (serena · nlm) |
| Long-term memory | ✕ | ✕ | ○ javis_memory + hooks |
| Owner source-of-truth link | ✕ | ✕ | ○ NotebookLM required |

### F. Organization · autonomy — what Jarvis onboarding uniquely adds

| Item | ① Traditional terminal | ② cys + plain | ③ cys + Jarvis |
|---|---|---|---|
| Team formation | ✕ | ✕ (a one-sentence declaration promotes) | ○ 5 nodes automatic + automatic department boot (2nd declaration) |
| Delegation · verification loop | ✕ | ✕ | ○ tickets · reviewers · RSI · eval |
| Finding-sharing between nodes (radio) | ✕ | ✕ | ○ discovery channel for parallel tickets (no decision traffic) |
| Cross-session work recovery | ✕ | △ pane level only | ○ SESSION_STATE · RECOVERY |
| Autonomous piloting | ✕ | ✕ | ○ 4-way convergence · denylist boundary |
| Safety gates | △ Claude defaults | △ defaults (+ worker discipline for executables only) | ◎ role-capability-gate · grill |
| Progress reports · monitoring | ✕ | ✕ | ○ report · HUD · Feed |

The **①→②** gap is what you get **from installation alone** — auto-deployment of the
full skill set (a 570+ file pack) into an isolated config, observation, inter-pane
communication, `~/.claude` protection, and skills, categories that simply do not exist in
a traditional terminal. The **②→③** gap is organization, memory, and autonomy (Jarvis's
unique value): team formation, ticket/reviewer/RSI/eval loops, cross-session recovery
(`SESSION_STATE`/`RECOVERY`), radio finding-sharing, and autonomous piloting with a
denylist boundary. The only real friction in ② is two one-time gates:

> **F1** = Claude Code's own first-run dialog (5 steps: Enter → security note → terminal
> setup → folder trust → bypass warning) needs one human pass. **F2** = the isolated
> config keeps Keychain credentials per config path
> (`Claude Code-credentials-<sha256(path)[:8]>`), so it needs its own `/login` once.

Moving from ② to ③ is a **single sentence**: "you are the master."

> The figures above are measurements on the v0.14.x line, as the lead-in says. The pack at the 0.15.4 tag has 109 skill directories (0.15.3 took six paid-vendor skills out of the pack).

## JavisRadio vs AgentRadio — 우리가 우세한 것, 부족한 것 · JavisRadio vs AgentRadio — where we lead, where we fall short

cys의 수동적 인지 계층(설계 원칙 6 · T5-20)은 Coral Protocol의 연구 **AgentRadio**
(arXiv:2607.28430)의 3 프리미티브를 이식해 기계 게이트로 격상한 재구현입니다.
원 연구는 "4개의 코딩 에이전트가 일을 멈추지 않고 서로의 방송을 듣게 하면"(passive
awareness) SWE-Atlas QnA 124태스크에서 단일 32.3% → 4에이전트 62.1%가 됨을 통계
검정(McNemar p=0.0023)으로 보였고, DeepSeek 재현(29.0%→50.8%, p=0.0026)과 **B1 예산
통제군**(1명에게 6배 예산을 줘도 37.9% — "컴퓨팅을 더 써서 이긴 것 아니냐"는 반박을
설계로 차단)까지 갖춘 교과서급 실험입니다. 아래는 원 논문·원 소스 전수조사(2026-08-14,
두 독립 세션 + 적대 검증 2기 + 수치 재실행의 삼중 검증)로 10개 축을 채점한 판정 —
**어디서 이기고 어디서 지는지**를 먼저 보입니다.

### 한눈에 보는 판정 — cys/자비스 기준: 우세 8 · 조건부 우세 1 · 열세 1

| # | 비교 축 | 판정 | 한 줄 근거 |
|---|---|:---:|---|
| 1 | 통신 (수동적 인지) | ⚠️ 조건부 우세 | 3 프리미티브 이식 + 방어 14종·유실 0 표면화(중복은 감사 가능한 예외)·철회 시 오염 연쇄 폐쇄·멱등 큐 — 단, **개념의 원조와 실전 데이터는 AgentRadio** |
| 2 | 역할 구성 | ✅ 우세 | 이종 3사 리뷰어(claude·agy·codex)로 상관 오류 차단 vs 동종 모델 4기(넷이 같은 착각을 하면 못 잡음) |
| 3 | 검증·품질 게이트 | ✅ 우세 | 증거 없는 완료 보고는 exit code로 기계 거부 + 4자 수렴 게이트 vs 파이프라인의 유일한 기계 게이트가 answer.txt 존재 확인 — 만장일치는 "APPROVE를 눈으로 세라"는 프롬프트 문장 |
| 4 | 복원·내구성 | ✅ 우세 | 다층 복원 정본(SESSION_STATE·RECOVERY·todo 영속) + 실사고 기원 수리(메시지 소실 AA20→단일 임계구역, 쿼터 72% 소진→미션 게이트) vs 프로세스 재개 단층 — 서버 사망=팀 상태 전멸, 토큰 만료=공회전 |
| 5 | 자원 통제 | ✅ 우세 | 착수 전 자원 게이트·프로세스 원장·그룹 정리 vs 없음(컨테이너 통째 폐기에 의존) |
| 6 | 사람 개입 (HITL) | ✅ 우세 | 승인 Feed(exit 0/2/3)·kill-switch·denylist 경계 vs "인간에게 묻지 마라"가 사양 |
| 7 | 실사용 범용성 | ✅ 우세 | 상시 운영 + 스킬 114종 + 다부서 + 오프라인 로컬(네트워크 리스너 0) vs 벤치마크 1도메인 재현용(Docker+Modal 클라우드+Harbor 버전 고정 필수, 레포 활동 17일) |
| 8 | 배포 성숙도 | ✅ 우세 | 공증·서명 2채널 자동 업데이트·6플랫폼·출고 게이트 CI vs 무패키징·버전 0.1.0 하드코딩·체크섬 없는 구글드라이브 106MB JAR |
| 9 | **성능 실측 증명** | ❌ **열세** | AgentRadio는 공개 벤치마크 124태스크 × 4구성 × 2모델 + 통계검정으로 자기 방식을 증명 — **우리는 시스템 수준 정확도 실측이 없음** (해소 착수: 같은 문제지로 자비스판 벤치마크 JAVIS-BENCH 파일럿 가동) |
| 10 | 생태계 | ✅ 우세 | 결정론 도구 86 + 스킬 114 + 이종 CLI 어댑터가 **이미 내부에서 가동** vs 프리미티브 3종(외부에 MCP 오픈 프로토콜·에이전트 생태계 야망은 보유) |

> 공정 각주: AgentRadio는 하나의 가설을 증명하기 위한 **연구 산출물**이라 5·6·8축의
> 부재는 설계 목적 밖입니다. 총점이 아니라 축별 근거로 읽어야 하며, 9축 열세는 우리의
> 다음 숙제로 명시합니다. 채점(같은 회사 AI 심판)도 전 구성에 동일 심판이 고정돼
> **L2→L3 상대 비교에서는 편향이 상쇄**됩니다 — 편향이 위협하는 건 절대 수치와 "1위"
> 서사 쪽(현 리더보드 단일 1위 63.17%가 62.1%를 상회하나 ±5 수준 신뢰구간이 서로
> 겹쳐 어느 쪽 우위도 통계적 단정은 불가 · AgentRadio는 미등재 자기보고). 비용도 저자 공개 수치로 태스크당 $2.96 → $19.45(6.6배)입니다.

### 정량 저울 — 숫자로 보는 체급 차이 (전 수치 실측·재검증)

| 지표 | AgentRadio | cys/자비스 스택 |
|---|---|---|
| 코드 규모 | 약 3,300줄 (Python 2,017 + 셸 1,301) | **약 169,000줄** (Rust 63,371 + 팩 Python 105,833 등) = **약 50 : 1** |
| 자체 코드 테스트 | **0건** (자체 하네스 테스트·CI 없음) | **약 1,700건** — Rust `#[test]` 883(src)·920(전 레포) + 팩 531 + radio 297(레드팀 23종 포함·당일 재실행 전건 PASS) + UI 테스트 파일 16 |
| 통신 표면적 | 프리미티브 3종 | CLI 서브커맨드 66종 (radio 하위명령 17·exit 계약 10종 포함) |
| CI | 없음 (보이는 커밋 1개) | 5레인 + 불안정 테스트 게이트 + 공증 회귀 검사 |
| 벤치마크 자산 | **124문제 · 루브릭 1,306개 · 오염 감지 카나리아 · 통계 검정** (상대의 최강점) | 없음 — JAVIS-BENCH로 착수 |

> 규모 50:1은 양날의 검입니다 — 우리 깊이의 증거인 동시에 그만큼 복잡하다는 뜻이고,
> 그들의 작음(한나절이면 전수 감사 가능)은 과학적 미덕입니다. 단 그 미덕은 감사
> 불가능한 106MB 서버 바이너리가 깎아 먹습니다.

### ❌ 우리가 부족한 것 — 숨기지 않고 전부 (같은 전수조사의 반대면)

| # | 부족 항목 | 사실 |
|---|---|---|
| 1 | **공개 벤치마크 증거 0** | "오케스트레이션이 성적을 올린다"는 결과 수준 증명이 우리에게 없음 — 같은 문제지(SWE-Atlas QnA)로 단일 vs 자비스식 오케스트레이션을 채점하는 JAVIS-BENCH 파일럿을 착수해 해소 진행 중 |
| 2 | **지적 우선권은 상대** | 수동적 인지 개념·3 프리미티브는 AgentRadio의 것 — 우리 사양서가 명문으로 이식 선언. 우리는 강화 이식판 |
| 3 | **단일 머신·노드 인증 없음** | radio는 단일 머신 전용이고 노드 인증이 없음('master' 이름은 무조건 허용) — 상대의 MCP 서버는 크로스 프레임워크·멀티호스트 지향 |
| 4 | 기타 알려진 한계 | 비용 공표치 없음(상대는 6.6배까지 공개) · Windows Authenticode 미서명 · radio 자체 문서도 완전한 exactly-once·무청각 0은 보장 못 함을 자인(격상은 부분적) |

### 상세 — radio 계층 1:1 대조 (구조 우위의 근거)

| | AgentRadio (원 연구) | JavisRadio (cys 팩) |
|---|---|---|
| 표면적 | 프리미티브 3종 (create_thread / send_message / wait_for_mention) | 대응 3종 + 방어 14종 = 서브커맨드 17종 |
| 방송 진위 | 검증 없음 — 내용 그대로 전파 | FACT는 증거(파일·라인·스니펫) 실존을 기계 검증 — 실패 시 가설·미검증으로 자동 강등 |
| 중복·유실 | 멱등키·ack·순번 없음(멘션은 서버 push, 타임아웃 폴백 감지가 grep 문자열 세기) — 중복 제거를 LLM 인지에 위탁 | 단조 seq + 표면화/수용 커서 분리 — "0회 금지 > 1회 초과 금지" 불변식 위계 |
| 거짓 방송 철회 | 개념 없음 | `retract` — 철회하면 그 방송을 인용한 방송까지 오염 연쇄 폐쇄 |
| 완료 게이트 | 유일한 기계 확인 = answer.txt 존재(2시간 폴링) — 만장일치는 프롬프트 문장 | done-check가 미표면화·미해소 방송을 exit code로 거부 (exit 계약 10종) |
| 인프라 | 상주 메시지 서버(106MB JAR·인증키 'test') — 서버 사망 = 팀 상태 전멸 | 상주 서버 없음 — append-only 파일이 정본 (로테이션 seq 연속·폐쇄 후 보관 이동) |
| 남용 방어 | 없음 | 쿨다운 · 발신 차단기 · 비밀 마스킹 · 레코드 캡 · pause 격리 |
| 검증단 | 동종 모델 4기의 상호 합의 | 이종 3사 리뷰어 · producer≠evaluator 게이트와 결합 |

JavisRadio의 품질 증거는 테스트 297건/73 밀폐 케이스 — 레드팀 23종 포함, "위반이
정확한 exit로 막힌다"를 잠그는 적대 테스트 — 입니다. 9축 열세는 JAVIS-BENCH
본실험으로 해소를 진행합니다.

cys's passive-awareness layer (Design Principle 6 · T5-20) is a re-implementation of the
three primitives of **AgentRadio** (arXiv:2607.28430) by Coral Protocol, hardened with
machine gates. The original research showed that letting four coding agents listen
*while* they work lifts SWE-Atlas QnA task accuracy from 32.3% (single agent) to 62.1%
(four agents, McNemar p=0.0023), with a DeepSeek replication (29.0%→50.8%, p=0.0026) and
a **B1 budget control** (one agent with 6× budget still reaches only 37.9% — blocking
the "you just spent more compute" objection by design): textbook experimental work.
Below is the verdict of a full source-level survey of the original paper and repo
(2026-08-14; triple-verified — two independent sessions + two adversarial reviewers +
number re-execution), scored on 10 axes — **wins and losses first**.

### At a glance — from cys/Jarvis's side: 8 ahead · 1 conditional · 1 behind

| # | Axis | Verdict | One-line reason |
|---|---|:---:|---|
| 1 | Communication (passive awareness) | ⚠️ conditional lead | ports the 3 primitives + 14 defense commands · zero-loss surfacing (duplicates are audited exceptions) · retraction with contamination-cascade closure · idempotent queue — but **the concept and the field data belong to AgentRadio** |
| 2 | Role topology | ✅ ahead | heterogeneous three-vendor reviewers (claude · agy · codex) block correlated errors vs four same-model agents (a shared blind spot goes uncaught) |
| 3 | Verification & quality gates | ✅ ahead | completion claims without evidence are machine-rejected via exit codes + a four-party convergence gate vs a pipeline whose only machine gate is checking that answer.txt exists — unanimity is a prompt sentence ("count the APPROVEs yourself") |
| 4 | Recovery & durability | ✅ ahead | multi-layer recovery canon (SESSION_STATE · RECOVERY · persistent todos) + repairs born from real incidents (message-loss bug AA20 → single critical section; a 72%-quota burn → mission gate) vs single-layer process resume — server death = team state gone, token expiry = spin |
| 5 | Resource control | ✅ ahead | pre-start resource gate · process ledger · group cleanup vs none (relies on container disposal) |
| 6 | Human-in-the-loop | ✅ ahead | Approval Feed (exit 0/2/3) · kill-switch · denylist boundary vs "do NOT ask for human input" as the spec |
| 7 | Everyday generality | ✅ ahead | daily operation + 114 skills + departments + offline-local (zero network listeners) vs a single-domain benchmark reproduction requiring Docker + Modal cloud + pinned Harbor (17 days of repo activity) |
| 8 | Shipping maturity | ✅ ahead | notarization · dual-channel signed auto-update · 6 platform targets · release-gate CI vs no packaging · hardcoded version '0.1.0' · a checksum-less 106MB JAR from Google Drive |
| 9 | **Measured performance proof** | ❌ **behind** | AgentRadio proved its method on a public benchmark — 124 tasks × 4 configs × 2 model families with statistical testing — **we have no system-level accuracy measurement** (remediation started: JAVIS-BENCH, a pilot on the same task set) |
| 10 | Ecosystem | ✅ ahead | 86 deterministic tools + 114 skills + heterogeneous CLI adapters **already running in-house** vs 3 primitives (an MCP open-protocol agent-ecosystem ambition exists on their side) |

> Fairness note: AgentRadio is a **research artifact** built to prove one hypothesis, so
> the absence of axes 5·6·8 is outside its design goal. Read the per-axis evidence, not
> the totals; the axis-9 loss is our named next task. On judging (a same-vendor AI
> judge): the same judge is fixed across all configurations, so **the bias cancels out in
> the L2→L3 relative comparison** — what it does threaten is the absolute numbers and the
> "leaderboard #1" narrative (the current single-agent leader at 63.17% exceeds 62.1%,
> though the ~±5 confidence intervals overlap so neither direction is statistically
> settled; AgentRadio is self-reported, not on the leaderboard). Cost, per the authors'
> own figures: $2.96 → $19.45 per task (6.6×).

### The quantitative scale — size and depth, all re-measured

| Metric | AgentRadio | cys/Jarvis stack |
|---|---|---|
| Code size | ~3,300 lines (Python 2,017 + shell 1,301) | **~169,000 lines** (Rust 63,371 + pack Python 105,833 + more) = **~50 : 1** |
| Self tests | **0** (no tests or CI for its own harness code) | **~1,700** — Rust `#[test]` 883 (src) · 920 (whole repo) + pack 531 + radio 297 (incl. 23 red-team cases; re-run same-day, all PASS) + 16 UI test files |
| Communication surface | 3 primitives | 66 CLI subcommands (incl. 17 radio subcommands · a 10-code exit contract) |
| CI | none (1 visible commit) | 5 lanes + flaky-test gate + notarization regression check |
| Benchmark assets | **124 tasks · 1,306 rubrics · contamination canaries · statistical testing** (their strongest suit) | none — JAVIS-BENCH started to close this |

> The 50:1 ratio cuts both ways — evidence of our depth, and of our complexity; their
> smallness (fully auditable in an afternoon) is a scientific virtue, though one
> undercut by an unauditable 106MB server binary.

### ❌ Where we fall short — all of it, from the same survey

| # | Gap | Fact |
|---|---|---|
| 1 | **Zero public benchmark evidence** | we have no outcome-level proof that our orchestration raises task scores — JAVIS-BENCH (single agent vs Jarvis-style orchestration on the same SWE-Atlas QnA tasks) has been started to close this |
| 2 | **Intellectual priority is theirs** | passive awareness and the 3 primitives are AgentRadio's; our own spec declares the port. Ours is a hardened port |
| 3 | **Single machine, no node auth** | radio is single-machine and unauthenticated (the name 'master' is always trusted) — their MCP server aims at cross-framework, multi-host reach |
| 4 | Other known gaps | no published cost figures (they publish theirs, down to the 6.6×) · Windows binaries not Authenticode-signed · radio's own docs admit full exactly-once and zero deaf-windows are not guaranteed (the hardening is partial) |

### Detail — the radio layer 1:1 (the evidence behind the structural lead)

| | AgentRadio (original research) | JavisRadio (cys pack) |
|---|---|---|
| Surface | 3 primitives (create_thread / send_message / wait_for_mention) | those 3 + 14 defense commands = 17 subcommands |
| Broadcast truth | none — content relayed as-is | FACT claims machine-verified against evidence (file · line · snippet); failures auto-demoted to hypothesis/unverified |
| Duplication / loss | no idempotency keys, acks, or sequence numbers (mention delivery itself is a server push; the timeout-fallback detection is grep string-counting) — dedup delegated to LLM cognition | monotonic seq + separate surfacing/acceptance cursors — invariant hierarchy "never zero > never twice" |
| Retracting a false broadcast | no concept | `retract` — closes the contamination cascade, including broadcasts that cited it |
| Completion gate | the only machine check is that answer.txt exists (2-hour polling) — unanimity is a prompt sentence | done-check rejects unsurfaced/unresolved broadcasts via exit codes (10-code contract) |
| Infrastructure | resident 106MB message server (auth key 'test') — server death = team state gone | no resident server — append-only files are the source of truth (rotation keeps seq continuity, archive after close) |
| Abuse defense | none | cooldowns · per-sender circuit breaker · secret masking · record cap · pause isolation |
| Verifiers | four same-model agents agreeing with each other | heterogeneous three-vendor reviewers combined with producer≠evaluator gates |

JavisRadio's quality evidence is 297 checks across 73 sealed cases — including 23
red-team regressions, adversarial tests locking "a violation must be stopped by the
exact exit code". The axis-9 gap is being closed through the JAVIS-BENCH main
experiment.

## 자비스 스택 vs Hermes Agent — 대형 에이전트 플랫폼과의 정면 비교 · Jarvis stack vs Hermes Agent — head-to-head with a heavyweight platform

NousResearch **Hermes Agent**(스타 230,268 · 실행 코드 1,377,316줄 — 2026-08-14 실측/GitHub API)와
저장소 전수조사 + 독립 적대 리뷰로 비교했습니다. 덩치는 상대가 큽니다(코드 약 9배 · 테스트 약 20배).
9축 판정은 **자비스 우세 1 · Hermes 우세 4 · 반반 3**, 같은 층끼리 맞댄 14개 능력 비교는
**자비스 우세 6 · Hermes 우세 5 · 동급 3**입니다. 자비스가 우세한 6개는 전부 **"결과를 믿게 만드는
장치"**(신뢰·통제)이고, Hermes가 우세한 5개는 전부 **"어디서나 싸고 편하게"**(경제·편의·개방)입니다.
한 줄로 — **Hermes는 능력을 넓혔고, 자비스는 절차를 잠갔습니다.** 벤치마크 점수는 양측 모두
없습니다(자비스는 JAVIS-BENCH 준비 중). 전체 근거는 비교 보고서
`JAVIS-vs-Hermes-Agent-종합성능비교보고서-2026-08-14.md`(적대 리뷰 반영 확정본).

### ✅ 자비스가 우세한 것 — 신뢰·통제 6

| # | 능력 | 쉽게 풀면 (전부 실측) |
|---|---|---|
| 1 | 에이전트끼리의 사내 방송 | 자비스에는 일하면서 동료 소식이 흘러 들어오는 방송(JavisRadio)이 있습니다. Hermes 코어에는 이런 방송이 없습니다(전수 확인 — 가장 비슷한 것도 게시판을 주기적으로 확인하는 방식뿐) |
| 2 | 부하 AI가 먼저 보고하기 | Hermes의 부하 AI는 발신 기능이 꺼져 있어, 상사가 로그를 열어봐야 합니다. 자비스 워커는 master에게 보고를 직접 밀어 넣습니다 |
| 3 | 완료 보고의 기계 검사 | 자비스는 증거 없는 "다 했습니다"를 기계가 거부합니다. Hermes에도 검사 도구는 있지만 AI가 골라 써야 작동하고, 상시 장치는 "완료를 막지는 않는다"고 스스로 밝힌 알림 수준입니다 |
| 4 | 서로 다른 회사 AI 심사단 | 자비스는 Claude·Gemini·Codex 3사 리뷰어가 상근하며 통과 게이트에 연결돼 있습니다(같은 착각을 함께 할 확률을 낮춤). Hermes는 여러 회사 모델의 '자문'과 타사 AI '하청'은 있지만, 판정 게이트는 아닙니다 |
| 5 | AI 스스로 조직 꾸리기 | 자비스 master는 티켓 발행 → 워커 가동 → 검증 수렴까지 도구로 직접 합니다. Hermes의 팀 짜기(검증자·합성자 배치)는 사람이 명령줄로만 할 수 있습니다 |
| 6 | 사전 제동 + 배포 서명 | 자비스는 일을 시작하기 전에 자원 검사로 막고, 서명이 깨진 배포는 설치 자체를 거부합니다. Hermes는 서명·공증이 CI에 없고, 인증서가 없으면 조용히 건너뜁니다 |

### ❌ Hermes가 우세한 것 — 숨기지 않고 전부

| # | 능력 | 사실 | 왜 차이가 나는가 (보고서 §7-1) |
|---|---|---|---|
| 1 | 덩치·기능 폭 | 코드 9.1배 · 테스트 약 20배 · 도구 87종 · 스킬 197종 · 메신저 22종 · 실행 환경 7종 | 절반은 선택, 절반은 숙제 — 자비스도 메신저를 만들었지만 승인·보고용 2종만 좁게 만들었습니다(아래 '채널 브리지' 절). 접점을 넓히는 대신 "데이터는 내 컴퓨터를 떠나지 않는다"는 원칙을 지킨 선택이고, 폭 자체가 밀리는 것은 사실입니다 |
| 2 | 명령어 안전 검사 | 위험 명령 차단 엔진 4,919줄(111가지 패턴 · 숨긴 명령 풀어내기 · AI 심판) | 절반은 선택, 절반은 숙제 — 자비스는 검사를 '시작 전'과 '결과 나온 뒤'에 두었고, 실행 중간 검사가 얕은 부분은 가져와야 할 숙제로 인정합니다 |
| 3 | 비용 집계·부하 통제 | 부하 AI가 쓴 비용을 자동 합산 / 부하의 위험 명령은 기본 거부 | 비용 합산은 자비스가 갚을 숙제. 승인 방식 차이는 절반이 선택, 절반이 숙제 |
| 4 | 어디서나 이어지는 대화 · 표준 연결 | 터미널↔앱↔메신저가 같은 대화로 이어짐 / 외부 AI와 3가지 표준(A2A·MCP·ACP)으로 연결 | 대화가 기기를 따라다니려면 데이터가 컴퓨터를 떠나야 해서 원칙과 정면 충돌(선택). 표준 연결은 절반이 선택, 절반이 숙제 |
| 5 | 연륜·사용자 규모 | 스타 230,268 vs 27 · 기여자 398명 vs 사실상 1인 · 388일 vs 62일 | 철학도 숙제도 아닌 시간과 인원의 차이 |

### 차이의 뿌리 — 한 문단 요약

두 시스템은 지향점이 다릅니다. Hermes는 "**어디서나 함께 다니는 유능한 비서**"를 지향해 접점을
넓혔고(그들의 설계 문서: "capability lives at the edges"), 자비스는 "**내 컴퓨터 안에서, 결과를
믿을 수 있게**"를 지향해 경계를 잠갔습니다(우리 설계 문서: "로컬 우선 — 데이터는 머신을 떠나지
않는다"). Hermes가 우세한 축·항목 20개를 하나씩 실측으로 뜯어보면 — **8개는 자비스가 갚아야 할
숙제**(공개 벤치마크·Windows 서명·공급망 검사 등), **11개는 지향점이 달라 생긴 차이**(전부 또는
일부), **1개는 시간의 차이**입니다. 같은 잣대를 Hermes 쪽에도 적용했습니다. 항목별 근거(파일:줄)와
전체 표는 보고서 §7-1에 있습니다.

We compared NousResearch **Hermes Agent** (230,268 stars · 1,377,316 lines of executable code —
measured 2026-08-14 / GitHub API) via a full-repo survey plus independent adversarial reviews. It is
the bigger system (~9× code, ~20× test cases). Nine-axis verdict: **Jarvis ahead on 1 · Hermes ahead
on 4 · split on 3**; a same-layer comparison of 14 capabilities: **Jarvis ahead on 6 · Hermes ahead
on 5 · even on 3**. The six where Jarvis is ahead are all about **making results trustworthy** (trust
& control); the five where Hermes is ahead are all about **running anywhere, cheaply and
conveniently**. In one line: **Hermes broadened capability; Jarvis locked down procedure.** Neither
side has public benchmark scores (our JAVIS-BENCH is underway). Full evidence: the lane report
`JAVIS-vs-Hermes-Agent-종합성능비교보고서-2026-08-14.md` (adversarial-review-hardened).

### ✅ Where Jarvis is ahead — trust & control (6)

| # | Capability | In plain words (all measured) |
|---|---|---|
| 1 | A broadcast channel between agents | Jarvis has a radio (JavisRadio): news from teammates flows in while you keep working. Hermes core has no such broadcast (verified exhaustively — its closest thing is a board that agents poll) |
| 2 | Workers reporting on their own | Hermes child agents have their send capability stripped; the boss must open their logs. Jarvis workers push reports straight to the master |
| 3 | Machine-checked "done" | Jarvis rejects an evidence-free "done" by machine. Hermes has checking tools too, but the AI must choose to use them — and its always-on guard describes itself as an advisory that "never blocks completion" |
| 4 | A review bench from different vendors | Jarvis seats Claude, Gemini and Codex reviewers full-time, wired into pass/fail gates (so they don't share the same blind spots). Hermes has multi-vendor *advice* and delegate-to-other-AI skills — but not a verdict gate |
| 5 | Agents organizing their own team | The Jarvis master issues tickets, launches workers and checks convergence entirely through tools. Hermes's team topology (verifier/synthesizer) can only be set up by a human at the command line |
| 6 | Braking before work + signed releases | Jarvis blocks work before it starts if resources fail the check, and refuses to install a release whose signature fails. Hermes has no signing/notarization in CI, and its scripts quietly skip signing when credentials are absent |

### ❌ Where Hermes is ahead — all of it

| # | Capability | Fact | Why the gap exists (report §7-1) |
|---|---|---|---|
| 1 | Size & breadth | 9.1× code · ~20× tests · 87 tools · 197 skills · 22 messengers · 7 execution backends | Half choice, half homework — Jarvis built messaging too, but narrowly: two approval/report-only bridges (see 'Channel bridge' below). We kept "data never leaves the machine" instead of broadening; the width itself is genuinely behind |
| 2 | Command safety checks | A 4,919-line dangerous-command engine (111 patterns · de-obfuscation · an AI judge) | Half choice, half homework — Jarvis puts its checks before work starts and after results come out; the thinner mid-run check is homework we intend to import |
| 3 | Cost tracking & worker policy | Auto-sums what child agents spend / risky child commands denied by default | Cost rollup is homework for Jarvis. The approval-policy difference is half choice, half homework |
| 4 | Conversations that follow you · open standards | The same conversation continues across terminal↔app↔messengers / connects to outside AIs via three standards (A2A · MCP · ACP) | For a conversation to follow you across devices, data must leave the machine — a direct conflict with our principle (choice). Standards are half choice, half homework |
| 5 | Age & adoption | 230,268 vs 27 stars · 398 contributors vs effectively one person · 388 vs 62 days | Neither philosophy nor homework — a function of calendar and headcount |

### Where the differences come from — one paragraph

The two systems aim at different things. Hermes aims at "**a capable assistant that goes everywhere
with you**" and broadened its surfaces (their design doc: "capability lives at the edges"). Jarvis
aims at "**on my machine, with results I can trust**" and locked its boundary (our design doc:
"local-first — data never leaves the machine"). Taking the 20 axes/items where Hermes is ahead one
by one: **8 are homework Jarvis must do** (public benchmark, Windows signing, supply-chain checks,
…), **11 are differences born of the different aim** (wholly or partly), **1 is a function of
time**. We applied the same yardstick to Hermes's own weak spots. Item-by-item evidence (file:line)
and the full table: report §7-1.

## 자비스 스택 vs OpenClaw — 세계 1위가 "만들지 않겠다"고 적어 둔 자리 · Jarvis stack vs OpenClaw — the layer the world's #1 wrote down as "will not build"

**OpenClaw**(스타 386,229 · 포크 81,179 · 등록 기여자 372명 — 2026-08-14 실측/GitHub API)는 깃허브
역사상 별을 가장 많이 받은 소프트웨어입니다. 왓츠앱·텔레그램 등 메신저 26종으로 말을 걸면 내
컴퓨터에서 일해 주는 **개인 AI 비서**입니다. 저장소를 통째로 내려받아 전수조사하고(커밋 db4379bd)
10개 항목으로 대조했습니다 — 조사·판정·반박을 서로 다른 AI가 맡았고, 반박 단계에서 **틀린 주장 0건 ·
고칠 곳 10건**이 나와 전부 고쳤습니다. 결과는 **자비스 우세 4 · 반반 1 · OpenClaw 우세 5**이고,
덩치는 상대가 큽니다(제품 코드 약 86배 · 별 약 1.4만 배).

한 줄로 — 그들이 공식 문서(VISION.md:134-135)에 **"만들지 않겠다"고 적어 둔 두 줄**, 곧 "AI에게
상하 조직을 만드는 틀"과 "무거운 지휘 계층"이 바로 자비스가 하는 일입니다. 전체 근거는 비교 보고서
`자비스-vs-OpenClaw-전수조사-최종보고서-2026-08-14.md`(적대 리뷰 반영 확정본).

### ✅ 자비스가 우세한 것 — 지휘·검증·통제 4

| # | 능력 | 쉽게 풀면 (전부 실측) |
|---|---|---|
| 1 | 여러 AI를 조직으로 부리기 | 자비스는 감독관·일꾼·서로 다른 회사 검사관 둘까지 **네 자리가 살아 있는지 프로그램이 확인**하고, 부서를 통째로 복제합니다. OpenClaw는 AI가 새끼 AI를 부르는 깊이가 기본 1단이고, 마스터·일꾼·검사관 같은 역할 구분이 없습니다 |
| 2 | 결과를 믿기 전에 거르기 | 자비스는 **근거 없는 "다 했습니다"를 기계가 거부**하고, 검사관은 점수 대신 네 가지 결론(수용·수정·차단·상신)만 쓰며 통과 전에 반대 근거를 반드시 답니다. OpenClaw는 새끼 AI의 결과 검증이 "부모가 확인하라"는 **안내문 한 줄**이고 검사 담당 모듈이 없습니다 |
| 3 | 보안 (근소) | 자비스는 밖에서 들어오는 문을 만들지 않았고, 위험 명령 승인은 위조 못 하게 서명해 남기며, 비상 정지와 착수 전 자원 검사가 있습니다. OpenClaw는 코드 보안 실력은 최상급이지만 2026년 초 **암호 없이 열린 설치본 13.5만 대**·링크 한 번으로 원격 조종당하는 결함(다음 날 수정)·악성 스킬 341→824건·중국의 국가기관 사용 제한을 겪었습니다 |
| 4 | 배포·부품 무결성 | 자비스는 애플 공증을 자동으로 받고 앱과 운영팩을 각각 서명하며, **서명 목록에 없는 파일이 하나라도 있으면 설치를 거부**합니다. OpenClaw는 부품 관리는 모범적이지만, 누구나 올리는 스킬 장터에서 실제 악성코드가 유포됐습니다 |

**반반 1 — 되살리기**: 대화 기록을 안전하게 지키는 쪽은 그들, 조직 상태를 되살리고 **거짓 기록으로
그럴듯하게 되살아나는 것까지 막는 쪽**은 자비스(복원 직후 기록과 실제를 대조)입니다.

### ❌ OpenClaw가 우세한 것 — 숨기지 않고 전부

| # | 능력 | 사실 | 왜 차이가 나는가 |
|---|---|---|---|
| 1 | 메신저 연결 | 26종 + 같은 메시지가 두 번 처리되지 않게 막는 장치 / 자비스는 2종 | 절반은 선택, 절반은 시간 — 오너가 "텔레그램 제외, 슬랙·디스코드만"으로 범위를 잠갔고(2026-07-04), 1인이 관리할 수 있는 수가 둘입니다. **텔레그램·카톡만 쓰면 폰으로 승인할 수 없다**는 불편은 그대로 남습니다. 중복 방지도 사실 **상대의 26종 중 23종(88%)이 자비스와 같은 상태**입니다 |
| 2 | 테스트·자동검사 | 테스트 약 12만 건 · 검사 라인 86개 / 자비스는 1,664건 · 5개 | 대부분 덩치의 차이 — 제품 코드가 86분의 1이라 코드 1천 줄당으로는 41 대 27(1.6배)입니다. 다만 **어느 코드가 한 번도 실행 안 됐는지 재는 도구가 0개**인 것은 변명 못 할 숙제입니다 |
| 3 | 기능 폭 | 확장 152종 · 아이폰·안드로이드 앱 · 화면 21개 국어 / 자비스는 스킬 114+종 · 맥과 윈도우 | 대부분 선택 — 상대 확장 149개 중 **83개(56%)가 회사별 연결 어댑터**라 세는 대상이 다릅니다. 장터를 안 만든 것도 선택입니다(서명 목록에 없는 파일을 전부 거부하는 구조라 누구나 올리는 장터와 함께 갈 수 없음). 대신 **남이 만든 기능을 받아 쓸 수 없습니다.** 리눅스가 없는 것은 숙제입니다 — 코드는 준비돼 있고 배포 설정에만 자리가 없습니다 |
| 4 | 사용자·커뮤니티 | 별 38.6만 · 기여자 수백 명 · 주요 언론 보도 / 자비스는 별 28 · 포크 53 | 대부분 방향과 시간 — **바깥에 알리는 행위 자체가 오너 승인 없이는 금지**라 공개가 기본이 아닙니다(저장소·배포본은 공개, 최근 12개 릴리스 내려받기 20,624건). 다만 **"AI 한 대보다 나은가"를 증명하지 못한 것**은 숙제입니다 — 같은 문제로 시험했고 자비스 방식이 AI 한 대에 2:0으로 졌습니다(원인은 중간 전달에서 증거 원본이 요약돼 사라진 것) |
| 5 | 문서 | 770건 · 20개 국어 자동 번역 / 자비스는 한국어 254건 | 선택 — 이 문서들을 실제로 읽는 쪽은 사람이 아니라 **프로그램**입니다(지침이 AI에게 자동 주입되고, 실패하면 아예 켜지지 않음). 영문 README는 있습니다. 다만 **문서 사이트가 없어 저장소를 직접 읽어야 하는 것**은 숙제입니다 |

### 차이의 뿌리 — 한 문단 요약

두 시스템은 지향점이 반대입니다. OpenClaw는 "**누구나 어디서든 쉽게 쓰는 비서**"를 지향해 접점을
넓혔고, 그래서 공식 문서에 상하 조직·무거운 지휘 계층을 **만들지 않겠다고 적었습니다**. 자비스는
"**AI 여러 대를 믿을 수 있게 부리기**"를 지향해 그 지휘 계층을 본체로 삼았습니다. 상대가 우세한
12개 항목을 하나씩 뜯어보면 — **4개는 자비스가 갚아야 할 숙제**(실행 안 된 코드 측정·성능 증거·리눅스·문서
사이트), 나머지는 지향점이 달라 생긴 차이이거나 시간·인원의 차이입니다. 같은 잣대를 상대에게도
적용했습니다 — OpenClaw는 확장 프로그램이 본체와 똑같은 권한으로 돌고, 나쁜 확장으로 생긴 피해는
그들 정책상 보안 결함으로 접수되지도 않습니다. 폭과 개방성의 대가입니다. 그리고 자비스의 메신저
계층은 애초에 **OpenClaw를 전수조사해 배운 결과물**입니다(코드는 베끼지 않고 규칙만 다시 구현 ·
무엇을 거부했는지도 함께 기록).

**OpenClaw** (386,229 stars · 81,179 forks · 372 registered contributors — measured 2026-08-14 /
GitHub API) is the most-starred software project in GitHub history. It is a **personal AI assistant**:
message it on WhatsApp, Telegram or 24 other channels and it works on your machine. We cloned the whole
repository (commit db4379bd) and compared it across 10 areas — survey, scoring and rebuttal were done
by different agents, and the rebuttal pass returned **0 false claims · 10 corrections**, all applied.
Verdict: **Jarvis ahead on 4 · even on 1 · OpenClaw ahead on 5**, and they are the bigger system
(~86× production code, ~14,000× stars).

In one line — the two lines they put on their **"What We Will Not Merge"** list (VISION.md:134-135),
"agent-hierarchy frameworks" and "heavy orchestration layers", are exactly what Jarvis is. Full
evidence: the lane report `자비스-vs-OpenClaw-전수조사-최종보고서-2026-08-14.md`
(adversarial-review-hardened).

### ✅ Where Jarvis is ahead — command, verification, control (4)

| # | Capability | In plain words (all measured) |
|---|---|---|
| 1 | Running many AIs as an organization | Jarvis **checks by machine that four seats are alive** — chief of staff, worker, and two reviewers from different vendors — and can clone a whole department. OpenClaw agents spawn children at depth 1 by default, with no master/worker/reviewer roles |
| 2 | Filtering results before trusting them | Jarvis **machine-rejects an evidence-free "done"**, and reviewers use four closed outcomes (accept/revise/block/escalate) instead of scores, with a counter-argument required before passing. In OpenClaw, verifying a child's result is **one sentence of guidance**, and there is no verifier module |
| 3 | Security (narrow lead) | Jarvis opens no inbound door, persists risky-command approvals with unforgeable signatures, and has a kill switch plus a pre-flight resource check. OpenClaw's own security engineering is top tier, but in early 2026 it saw **135,000+ instances exposed without a password**, a one-click remote-execution flaw (patched next day), 341→824 malicious skills, and a Chinese government usage restriction |
| 4 | Release & supply-chain integrity | Jarvis notarizes automatically, signs app and pack separately, and **refuses to install if even one file is missing from the signed manifest**. OpenClaw's dependency hygiene is exemplary, but its open skill marketplace actually shipped malware |

**Even (1) — recovery**: they are stronger at protecting the conversation store; Jarvis is stronger at
restoring organizational state and at **blocking a convincing but false restore** (claims are
reconciled against measurement right after recovery).

### ❌ Where OpenClaw is ahead — all of it

| # | Capability | Fact | Why the gap exists |
|---|---|---|---|
| 1 | Messaging channels | 26 channels + duplicate suppression across the delivery path / Jarvis has 2 | Half choice, half time — the owner locked the scope ("exclude Telegram, Slack and Discord only", 2026-07-04) and two is what one person can maintain. The inconvenience is real: **if you only use Telegram, you cannot approve from your phone.** On duplicates, **23 of their 26 channels (88%) are in the same position as Jarvis** |
| 2 | Tests & CI | ~120,000 test calls · 86 CI lanes / Jarvis has 1,664 · 5 | Mostly a size difference — our production code is 1/86th, so per thousand lines it is 41 vs 27 (1.6×). But **having zero tooling to measure which code never runs** is homework with no excuse |
| 3 | Feature breadth | 152 extensions · iOS/Android apps · UI in 21 languages / Jarvis has 114+ skills · macOS and Windows | Mostly choice — **83 of their 149 manifests (56%) are per-vendor adapters**, so the two sides count different things. Having no marketplace is also a choice (our installer rejects any file absent from the signed manifest, which cannot coexist with an open one) — the cost is that **you cannot install someone else's add-on**. No Linux, however, is homework: the code is ready and only the release matrix has no slot |
| 4 | Users & community | 386k stars · hundreds of contributors · major press / Jarvis has 28 stars · 53 forks | Mostly direction and time — **publishing externally is forbidden without owner approval**, so going public is the exception (the repo and releases are public; 20,624 asset downloads across the last 12 releases). But **not having proven "is this better than a single AI?"** is homework — we ran the same tasks and our pipeline lost 2–0 to a single agent (raw evidence was summarized away between stages) |
| 5 | Documentation | 770 documents · auto-translated into 20 languages / Jarvis has 254, Korean | Choice — the primary readers of those documents are **programs, not people** (directives are injected into each agent, and a failed injection stops it from starting). An English README exists. Having **no documentation site** is homework |

### Where the differences come from — one paragraph

The two systems aim in opposite directions. OpenClaw aims at "**an assistant anyone can use
anywhere**" and broadened its surfaces — which is why its own vision document says it **will not
build** agent hierarchies or heavy orchestration layers. Jarvis aims at "**running many AIs so the
results can be trusted**" and made exactly that layer its core. Taking the 12 items where OpenClaw is
ahead one by one: **4 are homework Jarvis must do** (coverage measurement, performance evidence,
Linux, a documentation site); the rest are differences born of the different aim, or of time and
headcount. We applied the same yardstick to them — in OpenClaw, extensions run with the same
privileges as the core, and damage from installing a bad extension is not even accepted as a security
report under their policy. That is the price of breadth and openness. And our own messaging layer is
itself **what we learned by surveying OpenClaw** (no code copied — rules re-implemented, with what we
rejected written down too).

## Control Center (실시간 관제 + 영속 분석) · Control Center (real-time monitoring + persistent analytics)

앱의 전용 풀 패널 — cysd가 단일 RPC로 플릿·사용량·시스템을 제공하고(외부 대시보드 무의존),
영속 분석은 cysd 내장 SQLite(`analytics.db` · open 실패 시 graceful degrade)에 쌓입니다.
철학: **로컬 우선**(데이터가 머신 밖으로 나가지 않음) · 추가 인프라 0 · 에이전트 0ms
지연(hook은 fire-and-forget).

| 탭 (9) | 내용 |
|---|---|
| **Live** | 노드 플릿 · 하드웨어(CPU 코어별·GPU·NPU·MEM 2초 실시간) · 오늘 토큰/비용/모델믹스 · 경보 스트립 |
| **비용·효율** | 영속 집계 — 토큰 4분해 · 모델별 비용(단가미상 표시) · 캐시 절감·재사용율 · 조직단위 비용 |
| **스킬·에이전트** | 스킬/툴/위임 호출 집계 · 실패율(exit_code≠0) · 반복 실패 |
| **세션** | 세션 타임라인 · 활동 리본 · 전사 발췌 드릴다운 · ⭐즐겨찾기 · 🔒PII 가림 |
| **추세·주간** | 주간 WoW% 델타 · 효율 리더 · 스킬 자산(신규/휴면) |
| **학습** | 자기개선(RSI) 라운드 타임라인 · 채택/롤백 · 발견 누적 |
| **스킬 보드** | 큐레이션 스킬 버튼 클릭 = 일회용 워커 실행(HITL 미리보기) |
| **작업** | 모든 부서×노드의 현재 업무(관측 전용) · 자기보고/파생 신뢰 배지 |
| **승인 Feed** | 승인 요청 집중 처리(Allow/Deny) |

UI 소스(`ui/index.html`, 0.15.4)에는 위 9개 외에 **알람**(앱이 켜져 있는 동안의 경보 알림 기록)·**휴지통**·**오피스** 탭이 더 있어 탭은 모두 12개입니다(스킬 보드 탭은 기본 숨김).

그 밖에: ⌘K Command Palette(노드 점프·60% 컨텍스트 순회·승인 처리) · Glance 모드(⌘G,
비기술자용 요약 화면) · 워크스페이스 그룹 · **부서**(독립 데몬으로 프로젝트 격리) ·
RBAC PII 가림(`CYS_CONTROL_REDACT=1`). 상세 설계: docs/CONTROL_CENTER_DESIGN.md

A dedicated full panel in the app — `cysd` serves fleet, usage, and system over a single
RPC (no external dashboard needed); persistent analytics accumulate in cysd's embedded
SQLite (`analytics.db`, graceful degrade if it can't open). Philosophy: **local-first**
(data never leaves the machine) · zero extra infrastructure · 0 ms agent latency (hooks
are fire-and-forget).

Nine tabs: **Live** (node fleet · per-core CPU / GPU / NPU / memory at 2 s · today's
tokens/cost/model-mix · alert strip) · **Cost & Efficiency** (persistent aggregates,
token 4-way split, per-model cost with unknown-price flagged, cache savings/reuse) ·
**Skills & Agents** (skill/tool/delegation call counts, failure rate, repeat failures) ·
**Sessions** (timeline, activity ribbon, transcript-excerpt drill-down, favorites, PII
redaction) · **Trends & Weekly** (WoW deltas, efficiency leaders, skill assets) ·
**Learning** (RSI round timeline, adopt/rollback, cumulative discoveries) · **Skill
Board** (a curated skill button = a one-shot worker run with HITL preview) · **Work**
(current tasks across every department × node, observe-only, self-report vs. derived
trust badges) · **Approval Feed** (Allow/Deny). Plus: ⌘K Command Palette, Glance mode
(⌘G, a summary screen for non-technical users), workspace groups, **departments**
(project isolation via independent daemons), and RBAC PII redaction
(`CYS_CONTROL_REDACT=1`).

Beyond these nine, the UI source (`ui/index.html`, 0.15.4) has **Alarms** (a record of alert notices while the app is open), **Trash** and **Office** tabs, twelve tabs in all (the Skill board tab is hidden by default).

## 자비스 네이티브 기능 (22건) · Jarvis-native features (22)

> 설계 철학: **지침이 오케스트레이터에게 수동으로 시키는 모든 운영 의무 = 터미널의 기능 결함 목록.**
> ①규약→데몬 보증으로 기계화 ②자기보고 우선·화면 파싱은 fallback ③자동화 3단 안전등급(alert→escalate→act, deny-by-default).

| # | 기능 | 명령/이벤트 |
|---|---|---|
| T1-1 | **자기보고**: 에이전트가 상태·컨텍스트%·작업을 직접 신고 | `cys set-status --state working --context 57` → `status.changed` |
| T1-2 | **관제 보드**: 전 노드 1콜 요약 | `cys status [--json]` · `cys fleet`(전 부서) |
| T1-3 | **발신자 신원·ACL**: 커널 peer pid로 from 검증 + role→role 송신 정책 | `acl.json` · 거부 시 `acl.denied` |
| T2-4 | **컨텍스트 사이클 집행기**: 저장 지시→파일 게이트→clear→지침 재주입→재개 | `cys cycle-agent --role worker` |
| T2-5 | **에이전트 사망 즉시 감지** (+옵션 자동 재기동, 인증 오류 시 차단) | `agent.exited/recovered` · `cys node-recover --role X` |
| T2-6 | **조직 복원**: 토폴로지 영속 + 일괄 재기동·재주입 | `cys restore [--include-master]` |
| T2-7 | **디렉티브 드리프트 감지·재주입** | `cys reinject --role X [--check]` |
| T2-8 | **오케스트레이터 dead-man**: 단일 장애점 봉합 | `master.deadman` 이벤트 |
| T3-9 | **todo 워치**: 역할별 TODO 파일 mtime 감시→진행률 집계 | `todo.updated` · `cys todo-path` |
| T3-10 | **원샷 타이머** (+fresh TTL `--close-after`) | `cys schedule add --id x --in 20m --text ... --to role` |
| T3-11 | **역할 글롭 브로드캐스트** | `cys send --to 'reviewer-*' "..."` |
| T3-12 | **feed aging 재알림**: pending 승인 무음 적체 차단 | `feed.item.aging` |
| T3-13 | **입력 안전**: 타이핑 가드 · 원자 권위 전달 | `typing_guard` 거부 |
| T3-14 | **델타 읽기·완료 대기**: 단조 라인 커서 + 데몬측 regex 감시 | `cys read-screen --since N` · `cys watch --until <re>` |
| T4-15 | **kill-switch**: 큐 배달·스케줄 발화 동결 | `cys pause/resume` · `cys gate-check` |
| T4-16 | **승인 격상**: 화면 스캔→이벤트+feed (자동 응답 절대 없음) | `approval.request` |
| T4-17 | **헬스룰 조치 바인딩**(opt-in): queued 배달만 일시정지 | `cys add-health-rule n p --action pause-queue` |
| T4-18 | **트랜스크립트 해시체인 attest**: 변조 증거성(producer≠evaluator) | `cys attest pin/verify` |
| T4-19 | **recall 보존 정책**: 트랜스크립트 무한 성장 차단 | `CYS_RECALL_RETAIN_DAYS` |
| T5-20 | **수동적 인지(radio)**: 병렬 워커의 발견 공유 · FACT 진위검증(파일·라인·스니펫, 미검증은 자동 강등) · BLOCKER 게이트 · 결정 트래픽 금지 | `javis_radio open/send/wait/read` |
| T5-21 | **BOOT_SNAPSHOT**: clear/컴팩트 후 기억을 읽기전용 원장 다이제스트로 복원(명령형 문구 0 · 마스터 게이트 · 워커·리뷰어 pane 주입 0) | `javis_snapshot generate` |
| T5-22 | **귀속 판별 원장**: pane 텍스트 위조 의심 시 수정 착수 전 배달 원장 선행 조회(무증거 귀속 무효) | `javis_mission delivery-path`·machine-origin |

> Design thesis: **every operational duty the directives ask the orchestrator to perform
> by hand = a feature gap in the terminal.** ① convention → daemon-guaranteed
> mechanization ② self-report first, screen-parsing is the fallback ③ 3-tier automation
> safety (alert → escalate → act, deny-by-default).

- **T1 — identity & reporting**: self-reported status/context%/task (`cys set-status`);
  one-call fleet board (`cys status`, `cys fleet`); sender identity + role→role ACL
  (kernel peer-pid `from` verification).
- **T2 — resilience**: context-cycle executor (save → file gate → clear → re-inject →
  resume, `cys cycle-agent`); instant agent-death detection + optional recovery (blocked
  on auth error); org restore (topology persistence + bulk re-boot/re-inject); directive
  drift detection/re-injection (`cys reinject`); orchestrator dead-man (`master.deadman`).
- **T3 — coordination**: todo watch (per-role TODO mtime → progress rollup); one-shot
  timers with fresh TTL; role-glob broadcast (`cys send --to 'reviewer-*'`); feed-aging
  re-alert; input safety (typing guard, atomic authority delivery); delta read + wait
  (`cys read-screen --since N`, `cys watch --until <re>`).
- **T4 — safety & attestation**: **kill-switch** (`cys pause/resume`, `cys gate-check`);
  approval escalation (screen scan → event + feed, never auto-answers); health-rule
  action binding (opt-in, pauses queued delivery only); transcript hash-chain
  attestation (`cys attest pin/verify`, producer≠evaluator); recall retention policy.
- **T5 — cognition & attribution**: **radio** — parallel workers share findings, FACT
  truth-checking (file·line·snippet, unverified is auto-demoted), BLOCKER gate, decision
  traffic forbidden (`javis_radio open/send/wait/read`); **BOOT_SNAPSHOT** — restores
  memory as a read-only ledger digest after clear/compact (`javis_snapshot generate`);
  **attribution-arbitration ledger** — on suspected pane-text forgery, the delivery
  ledger is consulted before any fix begins; no-evidence attribution is void
  (`javis_mission delivery-path`, machine-origin).

## 자원 거버넌스 (3대 완화책) · Resource governance (three mitigations)

| 완화책 | 기능 | 명령/이벤트 |
|---|---|---|
| ① 로그인 감지 강화 | 모든 출력 라인에 헬스 룰(기본: Not logged in·401·token expired·rate limit) 매칭 → 30초 디바운스 push. **자기증폭 차단**: 경보 문장은 `‹health-rule›`로 전 트리거를 마스킹해 내보내고(발신 봉인 — 어떤 룰에도 재매칭 불가), 경보를 논하는 줄(기계장치 이름·인용·한글 산문)은 매칭에서 제외(수신 격리) | `health.alert` · `cys add-health-rule <name> <regex>` · `CYS_HEALTH_NARRATION_CJK_MIN` |
| ② 짧은 작업 단위 | idle(기본 300초 무출력) 감지 push → 분할·점검 판단 | `pane.idle` 이벤트 |
| ③ 서버 생명주기 강제 종료 | **scoped 실행**(새 프로세스 그룹+원장, 종료 시 그룹째 정리) · **close-surface**(자식 트리 전멸) · **watchdog**(load/자식 수/중복 명령 감지) | `cys run -- <cmd>` · `cys ps` · `cys kill <pid>` · `watchdog.*` |

| Mitigation | What it does | Command / event |
|---|---|---|
| ① Login-loss detection | Every output line is matched against health rules (default: `Not logged in` · 401 · token expired · rate limit) → 30 s debounced push. **Self-amplification is blocked**: alert lines mask their own triggers (send-side sealing) and lines *discussing* an alert are excluded from matching (receive-side isolation). | `health.alert` · `cys add-health-rule <name> <regex>` |
| ② Short work units | Idle detection (default 300 s of no output) pushes → split/check decision. | `pane.idle` event |
| ③ Forced server teardown | **Scoped execution** (new process group + ledger, torn down as a group on exit) · **close-surface** (child tree killed) · **watchdog** (load / child-count / duplicate-command detection). | `cys run -- <cmd>` · `cys ps` · `cys kill <pid>` · `watchdog.*` |

## 승인 Feed · 인플라이트 큐 · Approval Feed · in-flight queue

```bash
cys feed push --wait --title "git push 승인" --body "..."   # 결정까지 블록 (exit 0=allow, 2=deny, 3=timeout)
cys feed reply <request_id> allow                            # CLI 또는 UI Allow/Deny 버튼
```

자동 응답은 없습니다(HITL) — 요청 노드의 자기결재도 데몬이 거부합니다. 반복 위험 명령은
`cys approval sign`(master 전용, HMAC signed-prefix)으로 1회 서명해 통과시킵니다.

- 기본 전송(`cys send`)=**steer**: 즉시 stdin 주입 — 실행 중 입력을 조향으로 소화.
- `cys send --queued`=**followup**: 대상이 3초 이상 조용해지면 한 틱에 한 건씩 자동 배달.

- 부서장·본부 대표가 오너의 결정을 기다릴 때(0.15.4): `cys owner-need open/list/close` — 기록은 이 Feed 에 읽기 전용 카드(“오너가 필요합니다”)로 보입니다(Allow/Deny 단추도, 닫는 단추도 없습니다 — 닫는 것은 연 좌석뿐이고 어떤 기록도 오너 이름으로 닫히지 않습니다).

```bash
cys feed push --wait --title "approve git push" --body "..."   # blocks until decided (exit 0=allow, 2=deny, 3=timeout)
cys feed reply <request_id> allow                              # CLI, or the UI Allow/Deny buttons
```

There is **no auto-answer** (human-in-the-loop) — the daemon even refuses a requesting
node's self-approval. Repeated-risk commands are passed by signing once with
`cys approval sign` (master-only, HMAC signed-prefix).

- Default send (`cys send`) = **steer**: injected into stdin immediately, absorbed as
  steering while the target is running.
- `cys send --queued` = **followup**: delivered one item per beat once the target has
  been quiet for 3+ seconds.

- When a department head or the HQ representative waits for the owner's decision (0.15.4): `cys owner-need open/list/close` — the record shows in this Feed as a read-only card (“오너가 필요합니다”, the owner is needed); it has no Allow/Deny button and no close button — only the seat that opened it can close it, and no record is ever closed in the owner's name.

## 업데이트 — 이중 채널 + 무중단 · Updates — dual channel + zero-downtime

| 배지 | 채널 | 방식 |
|---|---|---|
| `!` | 앱(바이너리) | Tauri updater 서명 검증 → 세션 가드 → 설치·재시작 → 팩 반영+노드 자동 복귀 |
| `↻` | 팩(운영체계) | **무중단** — minisign 검증 → 원자 트랜잭션 → 라이브 노드 재주입. 재시작 0, 세션·데몬 생존 |

시작 시 + 6시간마다 조용히 확인. 재설치 후 "디스크는 새 버전·프로세스는 구 데몬" 스큐가
남으면 배지 클릭 교대 또는 유휴 자동 교대(라이브 세션 0일 때 — 무손실)로 해소됩니다.
진단·수리는 `cys doctor [--fix]`, 설치본 코드서명 봉인 자가진단은 `cys doctor app-seal`.

**커스터마이즈와 공존**: 사용자 수정본은 업데이트가 파괴하지 않습니다 — user-owned 파일은
보존+신버전 `.new` 병치, system 파일은 치유 전 `.user` 보존, `~/.cys/local/` 오버레이
(디렉티브 append·스킬 shadowing·훅 후행)는 업데이트가 존재 자체를 모릅니다.
`cys pack-plan`(사전 미리보기) · `cys pack-merge`(3-way/AI 병합) — 상세는
[User Manual §12.7](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/USER-MANUAL.md#127-커스터마이징--업데이트와-공존하는-방법).

**0.15.4 의 업데이트**: 새 판에서 빠진 파일을 지우거나 옮기지 않습니다. `<파일>.new` 는 지우거나 덮기 전에 항상
`<파일>.new.user` 로 먼저 남기고(남길 수 없으면 `.new` 를 그대로 둡니다), 점검(`preflight --fix`)과 부서 `agents.json`
다시 심기는 앞서 남긴 사본을 덮지 않습니다. 업데이트 때마다 '업데이트 경고(앱 안쪽 수정 확인 실패)' 알림이 뜰 수 있습니다 —
앱 안의 큰 런타임 파일(node, 약 110 MB) 하나를 읽지 못해 앱 안쪽 파일을 고치셨는지 확인하지 못했다는 뜻이며, 업데이트는
멈추지 않고 그대로 끝납니다. 앱 안쪽 파일을 직접 고치셨다면 그 내용은 보관되지 않고 사라질 수 있습니다.

### 되돌리기

이 판이 오동작하면 이전 공개 판으로 돌아가세요. 설치 파일은 [GitHub Releases](https://github.com/idoforgod/cys-terminal/releases)에서
이 판 바로 앞의 공개 판 항목에 있습니다(macOS `.dmg`, Windows `-setup.exe`). Windows에는 구조용 사본이 없습니다. 위 설치 파일을 직접
내려받아 다시 설치해야 합니다. 이전 공개 판 프로그램은 이미 설치된 더 새 팩(지침·도구·훅·스킬·설정)을 자동으로 덮어쓰지 않으므로,
되돌린 뒤에도 팩은 이 판의 것으로 남습니다. 가상 맥 한 대(Apple silicon)에서 0.15.4 위에 0.15.3 설치 파일을 다시 설치해 되돌리는 시험은
됐습니다(바이너리는 0.15.3, 팩은 0.15.4 상태로 남습니다). 인텔 맥과 Windows 에서는 시험하지 않았습니다.

| Badge | Channel | How |
|---|---|---|
| `!` | App (binary) | Tauri updater signature verify → session guard → install/restart → pack applied + nodes auto-return |
| `↻` | Pack (OS) | **Zero-downtime** — minisign verify → atomic transaction → live-node re-injection. No restart; sessions and daemon survive |

Checked quietly at startup and every 6 hours. If a "disk has the new version, process is
the old daemon" skew remains after reinstall, it resolves via a badge-click handover or
idle auto-handover (when there are 0 live sessions — lossless). Diagnose/repair with
`cys doctor [--fix]`; self-diagnose the installed build's code-signing seal with
`cys doctor app-seal`.

**Coexists with customization**: updates never destroy user-modified files — user-owned
files are preserved with the new version placed alongside as `.new`, system files are
preserved as `.user` before healing, and the `~/.cys/local/` overlay (directive append,
skill shadowing, hook trailing) is invisible to updates. Preview with `cys pack-plan`;
merge with `cys pack-merge` (3-way / AI).

**Updating to 0.15.4**: an update does not delete or move files that the new release dropped. A `<file>.new` is always saved
first as `<file>.new.user` before it is deleted or overwritten (if that copy cannot be saved, the `.new` is left as it is), and
the check (`preflight --fix`) and re-seeding of a department's `agents.json` do not overwrite a copy saved earlier. An
'update warning (app-internal edit check failed)' notice can appear at every update — it means one large runtime file inside
the app (node, about 110 MB) could not be read, so the app could not tell whether you had edited files inside it; the update does
not stop and finishes as usual. If you edited files inside the app yourself, that content is not kept and may be lost.

### Going back

If this release misbehaves, go back to the previous public release. Get it from
[GitHub Releases](https://github.com/idoforgod/cys-terminal/releases), in the entry of the public release just before this one (macOS `.dmg`,
Windows `-setup.exe`). No rescue copy exists on Windows: you must download that installer and reinstall it yourself. The previous
public release's program does not automatically overwrite an already installed newer pack (directives, tools, hooks, skills,
settings), so after going back the pack stays at this version. Going back from this release to the previous one (0.15.3) has been
tested once: on one virtual Mac (Apple silicon), the 0.15.3 installer was installed again over 0.15.4 (the program is then 0.15.3 and
the pack stays at the 0.15.4 state). It has not been tested on an Intel Mac or on Windows.

## 채널 브리지 (Slack·Discord) · Channel bridge (Slack · Discord)

함대의 승인 요청·보고를 외부 메신저로 내보내고, 허가된 발신자의 원격 승인을 받습니다 —
발신자 allowlist · 원격 승인 별도 허가 · 즉시 잠금(lockdown) · 모양 기반 redact 내장.
`cys channel status` 참조.

Export the fleet's approval requests and reports to an external messenger and accept
remote approvals from permitted senders — sender allowlist · separate grant for remote
approval · instant lockdown · shape-based redaction built in. See `cys channel status`.

## 프로토콜 · 환경변수 · Protocol · environment variables

NDJSON(한 줄 = JSON 하나), RPC 수십 종 + `channel.*` 13종, 이벤트 수십 종.
전수 목록과 환경변수 표는 [User Manual §16–17](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/USER-MANUAL.md)에 있습니다.

NDJSON (one line = one JSON), dozens of RPC methods + 13 `channel.*` methods, dozens of
events. The exhaustive lists and the environment-variable table are in
[User Manual §16–17](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/USER-MANUAL.md).

## 소스 빌드 (기여 시) · Source build (for contributors)

```bash
git clone https://github.com/idoforgod/cys-terminal
cargo build --release
./target/release/cysd &                      # 데몬 (중복 기동 자동 거부)

cd ui && sh build.sh                          # 프런트엔드 번들 (bun)
cargo build -p cys-app                        # dev 실행: ./target/debug/cys-app
bun x @tauri-apps/cli build                   # 배포 번들
```

주의: ui/ 수정 후 앱 재빌드 필요(프런트엔드가 바이너리에 임베드됨). 세션(PTY)은 데몬 소유 —
UI 재시작·앱 재설치에도 세션 유지(재attach).

```bash
git clone https://github.com/idoforgod/cys-terminal
cargo build --release
./target/release/cysd &                       # daemon (duplicate boot auto-refused)

cd ui && sh build.sh                           # frontend bundle (bun)
cargo build -p cys-app                         # dev run: ./target/debug/cys-app
bun x @tauri-apps/cli build                    # distribution bundle
```

Note: rebuild the app after editing `ui/` (the frontend is embedded in the binary). The
PTY is daemon-owned — sessions persist across UI restart and app reinstall (re-attach).

## 보안 모델 · Security model

- 네트워크 리스너 없음 — 사용자 소유 Unix 소켓(macOS) / DACL 봉인 named pipe(Windows)만.
- 발신자 신원은 커널 peer pid로 검증(자기신고 불신) · role→role ACL · 능력 게이트는
  deny-by-default(리뷰어는 읽기 전용).
- **귀속(누가 보냈나)은 화면 문자열이 아니라 배달 원장이 판정한다** — 자기신고·pane 문자열을
  불신하고, 원장 조회 증거 없이는 귀속 주장을 무효로 다룬다.
- 업데이트 이중 서명 — 앱은 Tauri updater 서명, 팩은 minisign(공개키 바이너리 핀·replay
  단조성·fail-closed).
- 승인 자동응답 없음(HITL) · 자기결재 차단 · 외부 URL은 하드 허용목록(로컬 설정으로만 확장).
- 발행 전 비밀/PII 게이트: `scripts/secret-scan.sh --all` (fail-closed). 비밀 마스킹은
  비가시 문자 우회를 하드코딩 열거가 아니라 **유니코드 카테고리 포괄**(Cc/Cf/Zl/Zp 제거)로
  차단한다("열거는 다음 우회에 진다 — 범주로 막는다").
- **출고 게이트**: 릴리스 전 실사용자 경로를 CI가 재현 — macOS는 사본에 quarantine을 부착 후
  Gatekeeper 실평가(spctl/codesign/stapler), Windows는 PE 평판으로 검증하고, 못 통과하면
  업로드 자체를 차단한다(fail-closed · 정적 패턴이 아니라 사용자가 실제로 걷는 경로를 재현).

취약점 신고: [SECURITY.md](SECURITY.md) · 상세: [Architecture & Philosophy §6](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/ARCHITECTURE-AND-PHILOSOPHY.md)

- No network listener — user-owned Unix socket (macOS) / DACL-sealed named pipe (Windows) only.
- Sender identity verified by kernel peer pid (self-report distrusted) · role→role ACL ·
  capability gates are deny-by-default (reviewers are read-only).
- **Attribution (who sent it) is decided by the delivery ledger, not screen strings** —
  self-report and pane text are distrusted, and an attribution claim without ledger
  evidence is treated as void.
- Dual-signed updates — app via Tauri updater, pack via minisign (public-key binary pin ·
  replay monotonicity · fail-closed).
- No approval auto-answer (HITL) · self-approval blocked · external URLs are a hard
  allowlist (extendable only via local config).
- Pre-publish secret/PII gate: `scripts/secret-scan.sh --all` (fail-closed). Invisible-
  character bypasses are blocked by **Unicode-category coverage** (removing Cc/Cf/Zl/Zp),
  not a hardcoded enumeration ("enumeration loses to the next bypass — block by category").
- **Release gate**: before a release, CI reproduces the real user path — on macOS it
  attaches quarantine to a copy and runs Gatekeeper for real (spctl/codesign/stapler),
  on Windows it verifies by PE reputation; if it can't pass, the upload itself is blocked
  (fail-closed · reproducing the path the user actually walks, not a static pattern).

Report vulnerabilities per [SECURITY.md](SECURITY.md); details in
[Architecture & Philosophy §6](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/ARCHITECTURE-AND-PHILOSOPHY.md).

## 알려진 한계 · Known limitations

**0.15.4 릴리스의 한계** (전부는 [릴리스 노트](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/RELEASE_NOTES_0.15.4.md) 맨 앞에 있습니다):

- **이 판에 없는 것**: 전체 회의 기능(한 번의 호출로 모든 부서장에게 말하고 답을 모아 보기), 좌석의 답을 기록으로 남기는 기능, 좌석 목록과 부서 목록이
  바뀐 것을 파일로 남기는 기능(지금 목록은 `cys status --json` 이나 `cys fleet --json` 으로 다시 읽으셔야 합니다), 좌석 이름 붙이기, 사무실 앱이 터미널에
  자기 이름으로 말하는 전용 출처, PATH 자동 수리. 부서의 일반 작업 배정이 막히는 문제(수리가 남은 부서의 「작업 배정 관문: 보류」)와 마스터 창의 그림이 깨져
  보이는 문제(화면 크기를 바꾼 뒤, 예: `cys resize`)는 고치지 않았습니다.
- 심각한 결함의 자동 수리는 규칙 문장만 바뀌었고 프로그램이 지키게 하지는 않습니다. 규칙을 따르지 않는 좌석이 사소한 결함의 수리를 시작할 수 있고,
  수리 1건당 10회 한도는 0.15.3 과 같습니다.
- `turn_running`(좌석이 지금 일하는 중인지)은 표본으로 본 값입니다. 3초보다 짧은 응답은 일하는 중으로 보이지 않고, gemini 좌석은 늘 `null` 입니다.
- `cys owner-need`: 디스크 오류가 난 뒤나 업데이트로 데몬이 바뀌는 사이에는, 재시작 뒤 거절된 열기와 닫기가 기록으로 나타나거나 보류 중인 기록이 가려질 수 있습니다.
  그런 재시작 뒤에는 부서장이 `cys owner-need list` 를 다시 읽고, 좌석이 아직 기다리는 것은 다시 열며, 남은 헛 기록은 닫습니다.
- **알려진 결함(이 판에서 고치지 않았습니다)**: 승인 Feed 의 `feed.jsonl` 이 줄바꿈 없이 끊긴 줄로 끝난 뒤 이어 적은 줄은 재시작하면 복원되지 않습니다(0.15.3 에서 이미 있던
  결함). 오너 지시 장부는 끊긴 줄 뒤로 이어짐 검사가 다시는 통과하지 않을 수 있고, 답함으로 닫았다는 확인을 받고도 열린 채로 남을 수 있으며, 중단 뒤 다시 들이면 같은 기록이
  한 번 더 적힐 수 있습니다(0.15.3 과 같은 파일). 데몬이 사건을 알리는 길(이벤트 버스)에는 지연의 바닥이 있습니다: 초당 2,000건에서 99.9%가 7~11 ms 안이었고 한 번은 67 ms 였습니다.
- **옛 유료 스킬이 디스크에 남아 보일 수 있습니다**: 업데이트가 새 판에서 빠진 파일을 지우지 않으므로, 0.15.3 에서 팩에서 뺀 유료 공급사(ElevenLabs·HeyGen) 스킬 6개의 `SKILL.md` 는
  0.15.2 이하에서 바로 올리시면 6개 모두 남아 스킬 목록에 계속 보입니다. 0.15.4 를 새로 설치하시면 이 6개는 들어 있지 않습니다.
- **업데이트 순간의 저장**: 업데이트가 사본(`<파일>.new.user`, 셸 스크립트는 `<파일>.user`)을 남긴 직후, 지우거나 덮기 전에 같은 이름으로 다른 내용을 저장하시면 나중 내용은 사본 없이 사라질 수 있습니다.
- **Windows**: 실제 Windows PC 에서 설치와 업데이트를 아직 확인하지 못했습니다. 설치 파일과 실행 파일에 코드 서명이 없어 스마트 앱 컨트롤이 켜진 PC 에서는 실행이 막힐 수 있습니다(위 '설치').
- **되돌리기**: 시험은 가상 맥 한 대(Apple silicon)에서의 0.15.3 재설치 한 번뿐입니다(위 '되돌리기').

**이전부터의 한계**:

- macOS에서 sysinfo가 cmdline 전체를 못 읽으면 프로세스명으로 중복 그룹핑(과탐 가능).
- `cys run` 중 Ctrl-C로 CLI가 죽으면 그룹 정리가 watchdog 주기(5초)로 넘어감.
- Control Center의 GPU/NPU 실시간은 현재 macOS(Apple Silicon) 전용 — Windows는 CPU/MEM만.
- NPU는 활용률(%) 공개 API가 없어 실측 전력(W)으로 표시(macOS).
- 단일-UID 신뢰 모델 — 승인 서명·자기결재 차단은 같은 계정 내 악성 프로세스에 대한
  암호학적 방어가 아니라 탐지·fail-safe 층입니다.
- **임무 게이트**는 동일 UID의 위조를 암호학적으로 막지 못합니다 — 배달 원장 감사흔적으로 다룹니다.
- **Windows 업그레이드 원자성** 수리는 맥 개발기 코드판독·모델검증까지이며, 실기 확인은 진행 중입니다.
- macOS 설치본(0.15.4)은 Apple 서명·공증본이라 보통 경고 없이 열립니다. 그래도 **“손상되었기 때문에 열 수 없음”**이 뜨면 원인은 둘입니다 — ①반쪽 설치(이미 설치된 앱 위에 덮어쓰기) ②quarantine/미공증. 판별은 `cys doctor app-seal`로 하고, 설치는 **“Install cys”** 를 쓰세요.
- **radio**는 교차채널 exactly-once·난청(놓침) 창 0을 원리적으로 보장하지 못합니다(해소 불가 — 관리 대상 잔여 리스크).

**Limits of the 0.15.4 release** (all of them are at the very top of the [release notes](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/RELEASE_NOTES_0.15.4.md), Korean):

- **Not in this release**: the all-hands meeting feature (talk to every department head in one call and see each head's answer in one place); recording a seat's answer as a record;
  files that record changes of the seat list and the department list (read the current list again with `cys status --json` or `cys fleet --json`); naming seats; a dedicated
  origin for the office app to speak to a terminal under its own name; PATH auto-repair. Not fixed: the general-task assignment block of a department that still has repairs pending
  (“작업 배정 관문: 보류”, the assignment gate on hold), and the master window's drawing looking broken after the screen size is changed (for example by `cys resize`).
- The automatic repair of severe defects changed only as wording of the rule; the program does not enforce it. A seat that ignores the rule can start repairing a minor defect, and the limit of
  10 attempts per repair is the same as in 0.15.3.
- `turn_running` (whether a seat is working right now) is a sampled value. A reply shorter than 3 seconds does not show as working, and a gemini seat is always `null`.
- `cys owner-need`: after a disk error, or while an update swaps the daemon, a rejected open or close can appear as a record after the restart, or a pending record can be hidden. After such a restart
  the department head reads `cys owner-need list` again, reopens what a seat is still waiting for, and closes the stray records.
- **Known defects (not fixed in this release)**: a line appended after the approval Feed's `feed.jsonl` ended in a line cut short without a newline is not restored after a restart (a defect already in 0.15.3).
  The owner-order ledger may never pass its continuity check again after a cut line, can stay open even after you got a confirmation that it was closed as answered, and can write the same record one more
  time when the same input is fed again after an interruption (the same file as in 0.15.3). The daemon's event bus has a latency floor: at 2,000 events per second, 99.9% were within 7–11 ms and one took 67 ms.
- **Old paid skills may still show on disk**: an update does not delete files the new release dropped, so the `SKILL.md` of the six paid-vendor (ElevenLabs · HeyGen) skills that 0.15.3 took out of the pack all
  remain, and keep showing in the skill list, if you upgrade straight from 0.15.2 or older. A fresh install of 0.15.4 does not contain these six.
- **Saving at the moment of an update**: if you save different content under the same name right after the update has left its copy (`<file>.new.user`, or `<file>.user` for a shell script) and before it deletes or overwrites, the later content can be lost without a copy.
- **Windows**: installation and update have not been checked on a real Windows PC yet. The installer and executables are not code-signed, so they may be blocked on a PC with Smart App Control on ('Install' above).
- **Going back**: the only test is one reinstall of 0.15.3 on one virtual Mac (Apple silicon) ('Going back' above).

**Limits carried from before**:

- On macOS, if sysinfo can't read the full cmdline, processes are grouped by name
  (possible over-grouping).
- If the CLI dies via Ctrl-C during `cys run`, group cleanup falls to the watchdog cycle (5 s).
- Real-time GPU/NPU in Control Center is currently macOS (Apple Silicon) only — Windows
  shows CPU/MEM only. NPU has no utilization-% public API, so actual power (W) is shown.
- Single-UID trust model — approval signing and self-approval blocking are a
  detection/fail-safe layer, not a cryptographic defense against a malicious process
  inside the same account.
- The **mission gate** cannot cryptographically stop same-UID forgery — it is handled as
  a delivery-ledger audit trail.
- The **Windows upgrade-atomicity** repair goes as far as code review and model
  verification on a Mac dev machine; real-hardware confirmation is in progress.
- The macOS installer of 0.15.4 is Apple-signed and notarized, so it normally opens without a warning. If **“damaged and can't be opened”** still appears, there are two causes — ① a half-install (overwriting an already installed app) or ② the quarantine attribute / not notarized. Disambiguate with `cys doctor app-seal`; install with **“Install cys”**.
- **radio** cannot in principle guarantee cross-channel exactly-once or a zero-miss
  window (unresolvable — a managed residual risk).

## 문제 해결 · 초기화 · Troubleshooting · reset

- macOS **"손상되어 열 수 없음"** 은 두 원인입니다 — ① 반쪽 설치(드래그 복사 경합) ② quarantine 속성.
  판별은 `cys doctor app-seal`, 설치는 **"Install cys.app" 도우미** 사용을 권장합니다.
- **완전 초기화**(윈도우 WebView2 저장값·잔존 부서 격리본 삭제 포함)는
  [docs/GUIDE-clean-reset-KR.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/GUIDE-clean-reset-KR.md)를 따르세요.

- macOS **"damaged and can't be opened"** has two causes — ① a half-install (drag-copy
  race) or ② the quarantine attribute. Disambiguate with `cys doctor app-seal`; prefer
  the **"Install cys.app" helper** to install.
- For a **full reset** (including Windows WebView2 stored values and leftover department
  isolates), follow [docs/GUIDE-clean-reset-KR.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/docs/GUIDE-clean-reset-KR.md).

## 기여 · 라이선스 · Contributing · License

기여는 [CONTRIBUTING.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/CONTRIBUTING.md), 서드파티 귀속은 [NOTICE.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/NOTICE.md) 참조.
MIT License ([LICENSE](LICENSE)) · 문의: **cysinsight@gmail.com**

See [CONTRIBUTING.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/CONTRIBUTING.md); third-party attributions in [NOTICE.md](https://github.com/idoforgod/cys-terminal/blob/v0.15.4/NOTICE.md).
MIT License ([LICENSE](LICENSE)) · Contact: **cysinsight@gmail.com**
