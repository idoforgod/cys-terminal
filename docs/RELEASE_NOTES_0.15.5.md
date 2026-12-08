# cys 0.15.5 릴리스 노트

0.15.5 는 0.15.4(태그 v0.15.4) 다음 판입니다.

## 이번 판에 빠진 것과 한계

0.15.5 에서 빠진 것과 조심하셔야 할 점을 먼저 적습니다. 이번 판에 들어간 8개 변경 사항은 이 아래에 있습니다.

### 이 판에 들어 있지 않은 것

아래 항목은 검토를 통과하지 못했거나, 오너 결정·우선순위에 따라 0.15.6으로 넘겼습니다. 0.15.5 에서는 해당 기능이 동작하지 않으며, 0.15.4(또는 0.15.3)의 기존 동작을 그대로 유지합니다.

- 오너 지시 장부의 파일 진실화(P1)는 0.15.5에 들어 있지 않습니다. 코드 검토 2회와 설계 검토가 모두 탈락했습니다(동시 쓰기 배타성 W02와 회전 인계 I13-I16이 설계되지 않았습니다). 0.15.5는 0.15.4의 `javis_open_orders.py`를 그대로 쓰므로 비정상 상태 6가지 가운데 4가지에서 지시가 사라지거나 다시 열릴 수 있고, 오너 지시 O-20261122T231511Z-0c779f76(.105-.110)는 열린 상태로 남습니다.
- CSO 핑이 오너 지시로 섞여 들어가는 문제 수정(P1b)은 0.15.5에 들어 있지 않습니다. `javis_open_orders.py`를 함께 수정해야 해 P1 뒤에 진행하기로 했습니다. 0.15.5는 0.15.4와 동일하게 동작합니다.
- 검토 요청 전달을 응답 확인(ack) 파일로만 증명하는 기능(P9)은 0.15.5에 들어 있지 않습니다. 작업 좌석 여유가 부족해 0.15.6으로 넘겼으며(실제 운영 중 요청이 수신 창 입력란에 남은 사례가 있었습니다), 0.15.5는 기존 전달 방식을 유지합니다.
- 이벤트 버스 지연 개선(P11)은 0.15.5에 들어 있지 않습니다. 고치기 전에 원인 실측이 필요해 0.15.6으로 넘겼으며, 0.15.5는 0.15.4와 같은 이벤트 버스를 씁니다.
- 부팅 필수 승인 카드 표시 및 Windows 승인 검증 전체(P12, 축소 범위 P12a 포함)는 0.15.5에 들어 있지 않습니다. 오너 직접 지시(O-20261204T224722Z-dbed2eb3e4)로 0.15.5에 복귀시켰으나, 전체 설계 검토가 3건의 중대 결함(부서 목록에 없는 레인의 신원·퇴역 기록 부재, 팔레트 되돌리기 레인 바인딩 부재, Windows 검증·토스트 미비)으로 탈락했고, 축소 범위인 승인 카드 표시 수정(P12a)도 2차 코드 검토에서 3건의 중대 결함(레지스트리 파싱 오류 시 소켓을 거절해 개수를 지움, 겹치는 새로고침 시 보이던 카드가 잠시 빈 목록으로 지워짐, 제거된 레인의 지연 응답이 개수를 덮어씀)으로 탈락해 P12 전체를 0.15.6으로 넘겼습니다. 0.15.5는 0.15.4 화면을 그대로 씁니다.
- 기계적 규칙 강제 장치 전체(P13)는 0.15.5에 들어 있지 않습니다. 오너 직접 지시(O-20261203T225152Z-681f964b.1-.3, 2026-11-30 지시)로 0.15.5에 복귀해 6개 항목의 설계 문서를 작성했으나, 항목 a·b·c·d·f(직렬 체인 분할 금지, 단일 통합자, 봉인된 완료 기준, 착수 전 전제 확인, 인간 판단의 무음 대체 금지)의 코드는 0.15.6으로 넘겼고, 먼저 넣으려던 두 장치(빈 출력 리다이렉트 차단 장치와 최종 보고서 항목 e 검사 장치)도 설계 검토에서 4건의 중대 결함(쉘 구문 분석 없이 문자열로 판단해 오거절·누락 발생, 항목 e가 개수 없는 문구를 통과시키고 최종 보고서를 놓치며 Stop 훅이 화면 출력 뒤에 동작, 시간창·열린 지시 상태 재구성 없는 리플레이, 타임아웃 계약 불일치·Stop 거절 재진입 상한 부재 및 Codex·Gemini 좌석 미적용)으로 탈락해 0.15.5에서 빠졌습니다. 0.15.5에서는 이 규칙들을 프로그램이 강제하지 않습니다.
- 오너가 끈 좌석을 자동 복구하지 않도록 막는 오프듀티 기능(P14)은 0.15.5에 들어 있지 않습니다. 오너 직접 지시(O-20261204T104854Z-7ef00626)로 0.15.5에 복귀해 구현했으나 코드 검토에서 6건의 중대 결함(미확인 호출자를 오너로 취급하는 권한 구멍, 자동 회수·번호 워커 이름으로 주소 재획득, 토폴로지 쓰기 실패 시 성공 보고, 실행 중 레인 재사용 시 오프듀티 목록 소거, 마스터 사이클 검증자 깨우기 미호출, 깨우기 실패 시 표시 해제)으로 탈락해 0.15.6으로 넘겼습니다. 0.15.5는 0.15.4와 마찬가지로 끈 좌석이 자동 경로로 다시 켜질 수 있습니다.
- 검토자·기획자 Bash 허용 목록 전환 및 판정기 안전 실패 강화(Q1)는 0.15.5에 들어 있지 않습니다. 우선순위에 따라 0.15.6으로 넘겼습니다.
- 화면의 부정확한 결과 문구 정리(업데이트 경고, 복원 토스트, 팩 업데이트 문구 등)(Q3)는 0.15.5에 들어 있지 않습니다. 0.15.6으로 넘겼습니다.
- 업데이트·회전 뒤 역할이 없는 좌석으로 보낸 대기 메시지 처리 개선(Q4)은 0.15.5에 들어 있지 않습니다. 0.15.6으로 넘겼으며, 0.15.5에서는 0.15.4와 동일하게 보관 시간 만료로 처리됩니다.
- 자잘한 오동작 정리(오래된 cysd 사본, C8 정리, 재시도 시 자동 시작 누락 등)(Q5)는 0.15.5에 들어 있지 않습니다. 0.15.6으로 넘겼습니다.
- 문구 정리 과제(Q6)는 0.15.5에 들어 있지 않습니다. 문구 정리만 0.15.6으로 넘겼으며, 다운로드 페이지 릴리스 점검 항목(O-20261203T221043Z-b5108313.9-.10)은 넘기지 않고 0.15.5 릴리스 관문 절차로 유지합니다.
- `soul.md`와 `MASTER_DIRECTIVE` 시작 붙여넣기를 핵심 요약과 경로 안내로 나누는 작업(P16b)은 0.15.5에 들어 있지 않습니다. 오너 규칙(2026-11-28)에 따라 A/B 준수율 실측 시험이 먼저 필요해 0.15.6으로 넘겼으며, 0.15.5에는 장기 메모리 색인 16 KiB 상한(P16a)만 들어갑니다.
- 3D 사무실 앱 번들링(Windows, Mac)은 0.15.5에 들어 있지 않습니다. 앱이 완성된 뒤 다음 판에 묶기로 한 오너 결정(O-20261207T230422Z-518dd914)에 따라 0.15.6으로 넘겼습니다.
- 파이썬 전수 목록(`CENSUS.md`)의 신규 작성 대상 스크립트 9종(A1900 python census build list)은 0.15.5에 들어 있지 않습니다. P13과 별도 단위로 분리해 0.15.6으로 넘겼습니다.
- 심각한 결함 자동 수리 강제 및 30일 시도 한도·재적용·안전한 알림 경로 전체(P4)는 0.15.5에 들어 있지 않습니다. 오너 지시(af7988f0.4-.7, c4dc0861.3)였으나 전체 설계 검토(중대 결함 4건)와 축소판 설계 검토(P4a, 중대 결함 2건: 전달 막힘 S2 장애를 사소한 것으로 오분류해 알림과 마스터 깨우기를 지울 위험)가 모두 탈락해 0.15.6에 3개 단위로 나누어 다시 설계하기로 했습니다. 0.15.5는 0.15.4와 마찬가지로 규칙 문구만 있고 프로그램이 강제하지 않습니다.
- 멈춘 본부 마스터 좌석을 오너 위임으로 교체하는 전용 명령(AUTH-HEADSEAT-REPLACE)은 0.15.5에 들어 있지 않습니다. 계정 도구에 멈춘 본부 좌석을 교체할 권한 경로가 없어(2026-12-08 본부 좌석 무응답 시 대기 38건 발생) 0.15.6 신규 과제로 열었으며, 정확한 서피스·데몬 세대·세션에 묶인 복원 카드, 대기열 보존, 최종 무활동 확인, 역할·계정·모델·훅 검증, Control Center 거절 보고를 요구하고 생성자 전용 창 닫기와 종료된 CSO 회수 규칙은 유지하도록 설계할 예정입니다.
- 영문 티켓 프레임(`review-prompt`, `task-prompt`)(Q7)은 0.15.5에 들어 있지 않습니다. 3차 코드 검토에서 중대 결함 1건(비UTF-8 인자 바이트에서 서명 단계가 출력 없이 종료 코드 1로 실패, 이전 판에서는 오너 지시 유실 위험)으로 탈락해 전체를 0.15.6으로 넘겼으며, 0.15.5는 0.15.4의 프레임을 그대로 씁니다.
- `cys-dept rotate` 권한 및 부서 회전 개선(Q2)은 0.15.5에 들어 있지 않습니다. 오너 지시(O-20261204T104142Z-3a424533)였으나 설계 검토에서 두 차례 탈락했습니다(미확인 호출자를 좌석 없는 쉘로 취급해 다른 레인 워커가 부서를 회전할 수 있는 권한 구멍, 기존 데몬 종료 전 검증된 저장·복원 부재, 기동 실패 시 부서 등록 삭제). 0.15.5는 0.15.4의 회전 거절 관문을 그대로 유지합니다.
- 자동 PATH 수리 전체(Windows·macOS·Linux 및 선택 명령 `cys path-repair restore`)(P5)는 0.15.5에 들어 있지 않습니다. 오너 지시(O-20261204T104142Z-3a424533 2~3부)였으나, Windows 쪽은 실제 Windows 호스트에서 레지스트리 쓰기를 측정하지 않았고 기존 읽기가 손실 변환(`from_utf16_lossy`)을 쓰는 문제가 있어 제외했고, macOS·Linux 쪽도 코드 검토에서 3건의 중대 결함(쓰기 중단 시 쉘 설정 파일에 반쪽짜리 case 문이 남아 로그인 쉘이 깨짐, 보호 없는 `export PATH=`가 `errexit`·읽기 전용 PATH 환경에서 쉘을 종료시킴, `.zshrc`가 `.zlogin`보다 먼저 실행돼 기존 바이너리가 가려짐)이 재현되어 전체를 0.15.6으로 넘겼습니다. 0.15.5는 모든 운영체제에서 0.15.3과 같은 안내 전용 동작을 유지합니다.
- Codex 좁은 창·어두운 프롬프트 전달 막힘 해소(P2)는 0.15.5에 들어 있지 않습니다. 오너 지시(b70bd57c)였으나 설계 검토에서 오배달 위험 중대 결함 2건(빈 마커 줄과 정적 상태를 빈 입력창으로 오판할 위험, Windows에서 커서 오른쪽 글자를 무시해 오너가 쓰던 초안을 제출할 위험)으로 탈락해 0.15.6으로 넘겼습니다. 0.15.5는 잘못 제출하는 대신 대기열을 보류하는 0.15.4 관문을 그대로 유지합니다.
- 마스터 창 화면 깨짐(PTY 크기와 그리드 크기 불일치) 해소(P6)는 0.15.5에 들어 있지 않습니다. 오너 지시(538a4383)였으나 설계 검토에서 2건의 중대 결함(백그라운드 복구가 104칸 창을 35칸으로 줄여 스크롤백으로 옮기지 못하고 화면 내용을 잘라 냄, 대화 진행 중 상태 점검이 창 크기를 바꿔 전달 판단을 망가뜨림)으로 탈락해 0.15.6으로 넘겼습니다. 0.15.5는 0.15.4의 크기 처리 방식을 그대로 씁니다.

### 쓸 수 있지만 한계가 있는 것

- Windows 전체 미측정: 이번 판에 들어간 8개 변경 사항(P8, P7, Q8, P3, P10, P16a, Q9, P15)은 실제 Windows PC·러너·가상 머신에서 빌드하거나 실행해 확인하지 않았습니다(소스 검토와 macOS 모의 시험만 수행). Windows 런타임 동작과 스마트 앱 컨트롤(SAC) 평판은 모두 미측정입니다.
- 실행 중인 CSO 좌석의 모델 유지(P15): 0.15.5로 올리기 전부터 이미 실행 중인 CSO 좌석은 `/clear`를 거쳐도 기존 프로세스의 모델을 유지하며, 다시 띄우거나(relaunch) 복원해야 `claude-haiku-5-5` 지정이 적용됩니다. Claude 외 어댑터, 대화 중 `/model` 명령, 임의 쉘 래퍼는 지정 대상 밖이며, 실제 라이브 Claude 기동·네트워크 호출은 단위 시험에서 실행하지 않았습니다.
- 감독 도구 보고 대조의 남은 한계(P7): 여러 줄 부분 주장(`lines`, 범위 지정 등)은 검증 완료가 아니라 미판정(`NO_VERDICT/undecided`)으로 끝나며 사유 문구가 전체 파일 주장을 잘못 가리킵니다(`javis_overseer.py`). 벤치마크 기준선 대비 탐지 건수는 S 50/74(목표 56), M 111/163(목표 120)으로 목표에 못 미칩니다(H 66/189, 오배치 해시 0건 확인). 파일 수정 시각과 발신 시각이 같은 경우(`mtime == send_t`, Windows FAT32/exFAT의 2초 단위 포함)와 일반 부분어 불일치(`body` vs `prefix`)에는 모호성이 남고, Windows의 `os.open` 바이너리 플래그 미지정(CRLF·0x1A 영향)은 코드로만 확인했고 실측하지 않았습니다.
- 공개 저장소·배포 산출물 개인정보 정리의 미검사 영역 6곳과 이전 이력(Q9): 0.15.5 이전 판(0.15.4 이하)의 공개 Git 이력과 배포 파일은 바꾸지 않았습니다. 또한 다음 6개 영역은 검사하지 않았습니다(NOT SCANNED): (1) v0.15.4 이전 릴리스의 배포 자산(로컬 사본 없음), (2) Git 외부의 GitHub 텍스트·파일(릴리스 노트, 이슈, PR 대화, Actions 로그 및 아티팩트), (3) 실제 공개 웹사이트와 다운로드 파일, (4) 이미지 픽셀 내부(PNG 텍스트 청크만 읽음), (5) 앱 바이너리 내부에 brotli로 압축된 프론트엔드(Git 소스만 읽음), (6) 포크 및 어떤 ref에서도 도달할 수 없는 서버 객체. 개발자가 `~/.config/cys-terminal/secret-scan.local`(권한 600) 없이 제품 코드를 커밋하면 안전하게 실패(종료 코드 2)하며(`SECRET_SCAN_PATTERNS=none` 또는 파일 내 `none`으로 명시적 해제 가능), 다운로드 페이지 픽스처의 출간 도서 링크는 후속 판단 대상으로 남아 있고 Windows Git Bash 실행은 실측하지 않았습니다.
- 비밀 마스킹 기본 모드의 한계(P8): 기본 모드에서는 임의 문자열 마스킹이 꺼져 있어 JWT 변형 21종 중 12종이 기본 모드에서 통과할 수 있고, URI 변형 20종 중 9종은 두 모드 모두에서 통과할 수 있습니다. URI 비밀번호 안의 문자 그대로의 `?`나 `#`, 밑줄 결합 라벨(`client_secret=`, `GITHUB_TOKEN=` 등), `javis_state_ledger.py`의 폴백 복사본에는 적용되지 않습니다. `javis_approval_queue.py`의 별도 되쓰기 결함(서명 3b10c4819302)은 이번 판에서 고치지 않았고, 실제 운영 승인 저장소와 Windows 콘솔 인코딩(`PYTHONUTF8`)은 실측하지 않았습니다.
- 부서 작업 배정 관문 경고의 한계(P3): 관문 판정과 충돌 ID 목록을 두 번에 나누어 읽으므로 그사이 상태가 바뀌면 드물게 경고 없는 통과 티켓 1건이 생길 수 있습니다(코드 검토 수준, 미실측). 구버전 `cys` 바이너리와 새 팩을 함께 쓰면 열린 관문 티켓마다 목록 조회 실패 경고가 붙을 수 있습니다. Windows에서는 부팅 필수 수리 항목이 여전히 최종 승인되지 못하고 보류되며(P12는 0.15.6으로 이동), 라이브 데몬 동시 쓰기 경합은 실측하지 않았습니다.
- 승인 기록 끊긴 줄 복원의 한계(P10): 크래시로 멀티바이트 UTF-8 문자가 잘린 뒤 새 추가 쓰기로 줄바꿈이 봉인되면 압축(`compact_feed`)이 그 잘못된 UTF-8 줄을 보존(최대 200줄)하는데, 이 상태에서 0.15.4 데몬으로 내리면(downgrade) 데몬은 켜지지만 0건만 복원하고, 파이썬 폴백 리더 2곳(`javis_cycle_verifier.py`, `javis_teamtoken.py`)은 해당 줄이 순환 제거될 때까지 UTF-8 디코딩에 실패합니다. Windows에서는 상위 디렉터리 동기화가 무동작이고 외부 프로그램이 `feed.jsonl`을 열어 둔 경우 이름 바꾸기가 공유 위반으로 실패할 수 있으며(로그 기록 후 원본 유지), 실제 정전 시험과 Windows 런타임 시험은 하지 않았습니다.
- 부트스트랩 건강 테스트 환경 격리의 한계(Q8): 테스트 전용 안전장치이며, 네이티브 Windows Python에서 `USERPROFILE`이 빠졌을 때의 `HOMEDRIVE`/`HOMEPATH` 폴백은 그대로 남고 Windows 실측은 하지 않았습니다.
- 장기 메모리 색인 16 KiB 상한의 한계(P16a): 시작 컨텍스트 감소(약 89%에서 약 65%)는 시뮬레이션 수치이며, 업데이트 뒤 새 본부 좌석의 실제 라이브 시작 컨텍스트와 라이브 `/clear`, Windows 드라이브·UNC 경로는 실측하지 않았습니다.
- 0.15.4 앱과 0.15.5 팩의 조합 및 옛 판과 같은 팩 파일의 업데이트 처리(버전·벤더 테이블): 0.15.4 앱 바이너리에서도 0.15.5 팩은 실행되지만, CSO 클로드 좌석의 모델 지정 규칙(하이쿠 5.5)은 앱 자체를 0.15.5로 올릴 때까지 적용되지 않습니다. 또한 사용자가 팩 파일을 옛 공개 판과 바이트 단위로 완전히 같은 내용으로 바꿔 둔 경우, 변경되지 않은 기본 파일로 보아 새 판으로 업데이트합니다. 옛 판 파일을 그대로 유지하려면 `keep-mine` 설정을 사용하세요.

## 이번 판에 들어간 것

- 비밀 마스킹 확대(P8): 비밀 마스킹이 이제 JWT 와 계정·비밀번호가 든 주소(scheme://사용자:비밀번호@호스트)도 가립니다. 임의 문자열 마스킹은 선택 기능이며 기본은 꺼져 있습니다. 비밀번호가 든 주소가 담긴 Slack 알림은 발신 단계에서 거부됩니다.
- 감독 도구 보고 대조 개선(P7): 감독 도구의 보고 대조가 바뀌었습니다. 보고에 적힌 해시를 어느 파일의 것인지 가려 확인하며, 확실히 틀린 경우에만 허위 보고로 올립니다. 없는 파일 경로만으로는 더 이상 허위 보고가 되지 않습니다.
- 부트스트랩 건강 테스트 환경 격리(Q8): 테스트 전용 안전장치입니다(제품 파일 변경 없음). `run_bootstrap_health.py`가 실제 폴더 경로를 덮어쓰는 환경 변수 37개와 Windows 프로필 변수를 파일 상단에서 차단하고 자체 점검(`H-TEST-FENCE`)을 수행해, 쉘에서 물려받은 환경 변수 때문에 실제 레인 설정 파일이 덮어씌워지는 일을 막습니다.
- 부서 작업 배정 관문 완화(P3): 작업 배정 관문이 바뀝니다. 합쳐지지 않은 일반 수리 충돌은 더 이상 작업 배정을 막지 않고, 그 부서의 모든 티켓에 경고(건수·R-번호·합치는 길)로 따라갑니다. 기동 필수·보호장치 충돌, 대기 중인 수리, 읽을 수 없는 상태는 계속 막습니다.
- 승인 기록 끊긴 줄 복원(P10): 승인 기록 파일 끝이 잘린 뒤 추가된 새 요청도 데몬을 다시 시작하면 복원됩니다.
- 장기 메모리 색인 시작 붙여넣기 상한(P16a): 좌석 시작 시 장기 메모리 색인은 최대 16 KiB까지 온전한 줄로 붙여 넣고, 나머지는 원본 경로를 안내합니다.
- 공개 저장소·배포 산출물 개인정보 정리(Q9): 0.15.5부터는 개발 환경의 실제 화면 캡처 문구, 개인 홈 경로·스캐너 내 개인 리터럴, 다운로드 페이지 예시의 실사업자 정보, 테스트용 실제 부서명을 공개 저장소와 배포 산출물에 더 이상 싣지 않고 합성값과 로컬 패턴 파일로 대체했습니다. 이전 판(0.15.4 이하)의 공개 이력과 배포 파일은 변경되지 않았습니다.
- CSO 클로드 좌석 모델 지정(P15): 클로드로 시작하거나 다시 연결하는 CSO 좌석에는 기존 어댑터 설정과 별도로 하이쿠 5.5 모델을 지정합니다.

## 측정 결과

- Python 테스트(macOS, 총 219개 파일): 전체 실행에서 212개 파일이 통과했습니다(실패 0, 타임아웃 0). 나머지 7개 파일은 개별 격리 환경 실행(단일 통합 명령이 아님)에서 모두 통과했습니다.
- Rust 테스트(macOS): `lib` 1,704 통과 / 0 실패(3 무시), `cys` 837 통과 / 0 실패(4 무시), `cysd` 3,767 통과 / 2 실패(18 무시). `cysd`의 실패 2건(`a_working_directory_inside_a_pack_does_not_change_the_classification`, `an_update_that_kept_the_bytes_leaves_the_repair_in_force_with_its_vault`)은 같은 호스트의 0.15.4 태그(`f470ade4`, 3,762 통과 / 3 실패)에서도 동일하게 실패해 이번 판의 회귀가 아닙니다.
- Windows: 빌드·설치·런타임 테스트 모두 미측정(NOT MEASURED)입니다.

## 윈도우 스마트 앱 컨트롤(SAC)과 코드 서명

<!-- cys-win-sac: unsigned -->
**Windows 스마트 앱 컨트롤(SAC):** 이 판의 cys 설치 파일과 cys 실행파일은 코드 서명이 없습니다. 스마트 앱 컨트롤이 켜진 PC에서는 실행이 막힐 수 있으며, 이 판은 스마트 앱 컨트롤 적용 PC에서 검증하지 않았습니다.
**Windows Smart App Control:** this release's cys installer and cys executables are not code-signed. They may be blocked on PCs with Smart App Control on, and this release was not verified on a Smart App Control PC.

---

# cys 0.15.5 Release Notes (English)

0.15.5 follows 0.15.4 (tag v0.15.4).

## What Is Not in 0.15.5 and Known Limits

### Not in 0.15.5

The following items did not pass review or were deferred to 0.15.6 by owner ruling or priority. In 0.15.5 these behaviors remain at their 0.15.4 (or 0.15.3) state:

- Owner-order ledger "file is the truth" (P1): not in 0.15.5. Two code reads and the design read failed (writer exclusion W02 and rotation handoff I13-I16 undesigned). 0.15.5 keeps 0.15.4's `javis_open_orders.py` (4 of 6 dirty states can lose or re-open orders; owner order O-20261122T231511Z-0c779f76 .105-.110 stays open).
- CSO ping ingestion fix (P1b): not in 0.15.5; depends on P1 in `javis_open_orders.py`.
- Review delivery proven only by ack file (P9): not in 0.15.5; deferred to 0.15.6 for seat capacity.
- Event-bus latency fix (P11): not in 0.15.5; deferred to 0.15.6 pending cause measurement.
- Boot-critical approval card visibility and Windows validation (P12, including P12a): not in 0.15.5. Full design failed review (3 major: missing-from-depts.json lane identity, palette revert binding, Windows verification/toast), and narrowed slice P12a failed its second code read (3 major: registry parse-error route deletes count, overlapping refresh clears visible card to `[]`, stale reply writes count after lane removal). 0.15.5 keeps the 0.15.4 UI.
- Machine enforcement devices a–f (P13): not in 0.15.5. Items a, b, c, d, f code moved to 0.15.6, and the two planned devices (null-redirect gate and item e final-report gates) failed design review (4 major: regex over text without shell-syntax parsing, item e token/trigger/Stop-hook defects, replay gaps, timeout/re-entry bounds; Claude hooks do not bind Codex or Gemini seats).
- Off-duty seat protection (P14): not in 0.15.5. Failed code read (6 major: unresolved caller treated as owner, `reclaim_auto`/numbered worker reclaim, topology write failure reported as success, lane reuse erases off-duty map, verifier wake helper uncalled, failed wake clears mark). 0.15.5 keeps 0.15.4 behavior where an off-duty seat can be brought back by automatic paths.
- Security gates allow-list and fail-closed judge (Q1), screen result text fixes (Q3), queued messages to role-less seats after rotation (Q4), minor behavior cleanups (Q5), and text debts (Q6; the download-page checklist O-20261203T221043Z-b5108313.9-.10 remains a 0.15.5 release gate step): not in 0.15.5; deferred to 0.15.6.
- Splitting `soul.md` + `MASTER_DIRECTIVE` startup paste into core + pointer (P16b): not in 0.15.5; requires a measured A/B compliance test first (0.15.5 ships only P16a).
- 3D office app bundling for Windows and Mac (O-20261207T230422Z-518dd914): not in 0.15.5; deferred until the app is finished.
- A1900 Python census 9 scripts to build (`CENSUS.md`): not in 0.15.5; split into its own 0.15.6 unit.
- Serious-defect auto-repair enforcement, 30-day cap, replay/reapply, and durable notice path (P4): not in 0.15.5. Full design failed (4 major) and narrowed slice P4a failed (2 major: could silence an S2 delivery-blocked incident). 0.15.5 keeps 0.15.4 rule text without programmatic enforcement.
- Delegated replacement of a stopped head-office master seat (AUTH-HEADSEAT-REPLACE): new unit for 0.15.6; not in 0.15.5.
- English ticket frames `review-prompt` and `task-prompt` (Q7): not in 0.15.5. Failed third code read (1 major: signature step exits 1 with zero output on surrogateescape argv byte, while earlier tip risked losing an owner order). 0.15.5 keeps 0.15.4 frames.
- `cys-dept rotate` authority and rotation flow (Q2): not in 0.15.5. Design failed review twice (unresolved caller authority hole, no verified save/restore before daemon stop, launch failure removes registration). 0.15.5 keeps the 0.15.4 rotate gate.
- Automatic PATH repair on Windows, macOS, and Linux, plus optional `cys path-repair restore` (P5): not in 0.15.5. Windows registry write was never measured on Windows and uses lossy UTF-16 reading; Unix code read failed with 3 major findings reproduced in a temp HOME (short write breaks login shell parse, unguarded `export PATH=` aborts errexit+readonly PATH, `.zshrc` precedes `.zlogin` allowing shadowing). 0.15.5 keeps 0.15.3 notice-only behavior on every OS.
- Codex narrow-pane / dim-prompt delivery fix (P2): not in 0.15.5. Design failed review (2 major wrong-delivery risks: bare marker + quiet treated as empty composer; Windows could ignore text right of cursor and submit an owner draft). 0.15.5 keeps the 0.15.4 gate (blocked queue rather than wrong submit).
- Master pane PTY vs grid size mismatch fix (P6): not in 0.15.5. Design failed review (2 major: background heal shrinks a live 104-col pane to 35 cols losing screen content; status tick can resize during a live turn without idle/delivery coordination). 0.15.5 keeps 0.15.4 sizing.

### Known Limits of What Is in 0.15.5

- Windows NOT MEASURED (all 8 units): nothing in 0.15.5 was built or executed on a Windows host, runner, or VM; all Windows runtime behavior and Smart App Control reputation are NOT MEASURED.
- Running CSO seats (P15): an already-running pre-0.15.5 CSO seat keeps its process model across `/clear` until relaunched; non-Claude adapters, runtime `/model`, and arbitrary shell wrappers are outside launch pinning; live Claude execution was not run in unit tests.
- Overseer claim check (P7): multi-line part claims (`lines`, ranges) end undecided with a wrong reason sentence naming a whole-file claim; benchmark catch counts are below plan floors (`S 50/74` vs floor `56`, `M 111/163` vs floor `120`; `H 66/189` and 0 misplaced hashes verified); equal-timestamp ambiguity (`mtime == send_t`, including 2 s FAT32/exFAT granularity) and generic part-word mismatch remain; Windows `os.open` without `O_BINARY` is code-read only.
- Forward privacy scrub (Q9) and 6 NOT SCANNED areas: public git history and release artifacts of v0.15.4 and earlier are unchanged. Six areas were NOT SCANNED: (1) release assets before v0.15.4, (2) GitHub data outside git (release notes, issues, PR conversations, Actions logs/artifacts), (3) the live website and downloads, (4) image pixels (only PNG text chunks read), (5) brotli-compressed frontend inside app binaries (git sources read), and (6) forks and unreachable server objects. Developers without `~/.config/cys-terminal/secret-scan.local` (mode 600) fail closed (exit 2) unless `SECRET_SCAN_PATTERNS=none` or `none` in the file is set.
- Secret masking (P8): default mode leaves bare-random off (12/21 JWT variants slip in default mode; 9/20 URI variants slip in both modes; raw `?`/`#` in URI password, underscore-joined labels, and `javis_state_ledger.py` fallback copy are not covered); separate `javis_approval_queue.py` write-back defect (signature 3b10c4819302) is unchanged; live approval store and Windows console encodings are NOT MEASURED.
- Department task assignment gate (P3): verdict and conflict list are two separate reads (race not measured); pairing an older `cys` binary with the new pack adds a could-not-list warning to open-gate tickets; Windows boot-critical repair rows remain held (P12 moved to 0.15.6).
- Approval feed torn-tail replay (P10): if a crash tears a multi-byte UTF-8 character and a subsequent append seals it with `\n`, `compact_feed` preserves that invalid-UTF-8 line (up to 200 lines); a downgraded 0.15.4 daemon replays 0 rows and two Python fallback readers fail UTF-8 decoding until it rotates out; Windows directory sync is a no-op and external locks can cause rename sharing violations; power-loss and Windows runtime tests were not run.
- Bootstrap health test env fence (Q8): test-only; Windows `HOMEDRIVE`/`HOMEPATH` fallback when `USERPROFILE` is absent remains unfenced; Windows NOT MEASURED.
- Long-term memory index 16 KiB startup paste cap (P16a): startup context reduction (~89% to ~65%) is simulated; live head-seat start context, live `/clear`, and Windows drive/UNC paths are NOT MEASURED.
- 0.15.4 app binary with 0.15.5 pack and vendor-table file updates: with an 0.15.4 app binary, the 0.15.5 pack runs, but the CSO model rule (`claude-haiku-5-5`) is not enforced until the app itself is 0.15.5. In addition, a pack file you replaced with the exact bytes of an older released version is treated as unchanged and updated—use `keep-mine` to hold it.

## What Is in 0.15.5

- Secret masking expansion (P8): default secret masking now redacts JWTs and `scheme://user:password@host` URIs; bare-random masking remains opt-in (off by default); Slack approval notices containing credential URIs are rejected at send time.
- Overseer claim verification (P7): reported hashes are checked against the specific named file and raise `FALSE_REPORT` only on strict pre-send mismatches (never on missing paths alone).
- Bootstrap health test env fence (Q8): test-only guard (`run_bootstrap_health.py`, zero product files changed) that fences all 37 real-folder override env vars and Windows profile vars with a top-of-file guard and `H-TEST-FENCE` self-test so inherited shell variables cannot overwrite real lane configs.
- Department task assignment gate (P3): unmerged general repair conflicts no longer block task assignment—each ticket for that department carries a warning (count, R-IDs, merge path)—while boot-critical/protection conflicts, pending repairs, and unreadable state continue to block.
- Approval feed torn-tail replay (P10): new requests appended after a crash leaves an unterminated tail in `feed.jsonl` are restored after a daemon restart.
- Long-term memory index paste cap (P16a): at seat start, `memory/MEMORY.md` is pasted up to 16 KiB on complete line boundaries with a pointer to the original file path for the rest.
- Forward privacy scrub (Q9): from 0.15.5 onward, live screen-capture text, personal home paths, hardcoded personal scanner literals, real business details in download-page fixtures, and real department names in tests are replaced with synthetic placeholders and an untracked local pattern file (`~/.config/cys-terminal/secret-scan.local`); v0.15.4 and earlier public history and release artifacts are unchanged.
- CSO Claude seat model pin (P15): every Claude launch, relaunch, or restore of a CSO seat passes `--model claude-haiku-5-5` independent of adapter configuration.

## Measurements

- Python suite (macOS, 219 files total): 212 files passed in the whole run (0 failed, 0 timed out); the remaining 7 files passed in separate isolated runs (not one combined command).
- Rust suites (macOS): `lib` 1,704 passed / 0 failed (3 ignored); `cys` 837 passed / 0 failed (4 ignored); `cysd` 3,767 passed / 2 failed (18 ignored). Both `cysd` failures (`a_working_directory_inside_a_pack_does_not_change_the_classification` and `an_update_that_kept_the_bytes_leaves_the_repair_in_force_with_its_vault`) reproduce identically at tag v0.15.4 (`f470ade4`, 3,762 passed / 3 failed) on the same host and are not 0.15.5 regressions.
- Windows: NOT MEASURED (no Windows build, install, or runtime execution).
