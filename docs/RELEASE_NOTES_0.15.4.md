# cys 0.15.4 릴리스 노트

0.15.4 는 0.15.3(태그 v0.15.3) 다음 판입니다.

## 업데이트는 팩에서 파일을 지우지 않습니다

- 업데이트(앱을 시작할 때의 설치, 서명 업데이트, 직접 설치)는 팩에서 어떤 파일도 지우지 않습니다. 새 판에 더는 들어 있지 않은 파일도 그대로 남습니다.
- 팩 파일 옆의 `<파일>.new` 에 직접 써 넣으신 내용은, 업데이트가 그 파일을 지우거나 덮기 전에 `<파일>.new.user` 로 남깁니다. 남길 수 없으면 `.new` 를 그대로 둡니다.
- 고치신 셸 스크립트에서 윈도우 줄바꿈 문자를 정리하기 전에 원래 내용을 `<파일>.user` 로 남깁니다. 남길 수 없으면 정리하지 않습니다.
- 점검(`preflight --fix`)이 깨진 설정 파일을 치울 때, 앞서 치워 둔 사본을 덮지 않습니다(`.broken-preflight`, `.broken-preflight.2` 순서).
- 계정을 나눠 쓰는 부서의 `agents.json` 을 다시 심을 때, 내용이 다르면 먼저 `agents.json.before-seed` 로 남깁니다. 남길 수 없으면 바꾸지 않습니다.

## 직접 고친 기본 파일 (종전 규칙 그대로)

고치신 기본 파일 가운데 새 판이 다시 싣는 것은 0.15.0 의 규칙 그대로입니다: 기동에 필요한 파일, 잠금 보안 파일(`trusted-keys.json`), UTF-8 로 읽을 수 없는 시스템 파일은 새 판의 것이 자리를 차지하고 여러분의 내용은 `<파일>.user` 에 남으며(잠금 보안 파일은 사본을 남기지 못해도 새 판의 것으로 되돌립니다), 합칠 수 있는 파일은 새 내용에 여러분의 줄을 합칩니다.

## 0.15.3 에서 뺀 유료 스킬 6개는 디스크에 남아 계속 보입니다

0.15.3 에서 팩에서 뺀 다음 파일은 0.15.4 의 업데이트가 지우지 않습니다. 디스크에 있으면 스킬 목록에 계속 보입니다.

- skills/voice-clone-elevenlabs/SKILL.md
- skills/voice-clone-elevenlabs-chunk/SKILL.md
- skills/voice-clone-elevenlabs-synth-qc/SKILL.md
- skills/heygen-avatar-render/SKILL.md
- skills/heygen-avatar-render-api/SKILL.md
- skills/heygen-avatar-render-gate/SKILL.md

누구에게 남는가:

- 0.15.2 이하에서 바로 0.15.4 로 올리시면 6개 모두 남습니다.
- 0.15.3 을 거치셨다면, 직접 고치지 않은 파일은 0.15.3 의 업데이트가 이미 지웠고 0.15.4 는 다시 넣지 않습니다. 직접 고치신 파일은 남아 있습니다.
- 0.15.4 를 새로 설치하시면 이 6개는 들어 있지 않습니다.

더 쓰지 않으시려면 해당 스킬 폴더를 직접 지우시면 됩니다. 0.15.3 노트에서 예고한 '옛 스킬 파일을 지우는 방식의 재설계'는 이 판에 들어 있지 않습니다.

## 알려진 한계 (이 판에서 바꾸지 않은 것)

- 직접 고쳐 두신 내장 예약 작업은, 0.14.x 이하에서 올라올 때 데몬이 시작하면서 새 내장 정의로 통째로 바꿉니다(직접 추가한 작업은 남습니다. 수리 점검 작업은 설계상 언제나 되돌립니다).
- 앱은 시작할 때 팩 밖의 `~/.cys/feedback` 폴더를 한 번 지웁니다(0.15.2 부터의 동작).
- 부서를 시작할 때 그 부서의 `schedule.json` 을 다시 씁니다. 본부 전용 내장 작업 5개는 직접 고치셨어도 빠지고, `_doc`·`jobs` 밖의 항목도 빠집니다.
- 점검(`preflight --fix`)은 `schedule.json` 을 다시 정리해 쓰므로 줄 모양과 중복 키가 달라질 수 있습니다.
- 점검은 자동 생성 문서 `round/SILENT_FAILURE_CATALOG.md` 를 다시 만듭니다. 직접 고친 내용은 남지 않습니다.
- `acl.json` 에 owner 규칙을 넣을 때 줄바꿈이 CRLF 에서 LF 로 바뀝니다(규칙 내용은 그대로입니다).

## 윈도우 스마트 앱 컨트롤(SAC)과 코드 서명

<!-- cys-win-sac: unsigned -->
**Windows 스마트 앱 컨트롤(SAC):** 이 판의 cys 설치 파일과 cys 실행파일은 코드 서명이 없습니다. 스마트 앱 컨트롤이 켜진 PC에서는 실행이 막힐 수 있으며, 이 판은 스마트 앱 컨트롤 적용 PC에서 검증하지 않았습니다.
**Windows Smart App Control:** this release's cys installer and cys executables are not code-signed. They may be blocked on PCs with Smart App Control on, and this release was not verified on a Smart App Control PC.
