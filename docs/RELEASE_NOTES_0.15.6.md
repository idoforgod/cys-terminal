# cys 0.15.6 릴리스 노트

이 글은 태그 v0.15.6 을 붙인 뒤에 바로잡은 글입니다. 그 태그와 소스 압축 파일에 있는 같은 이름의 글에는 사실과 다른 문장이 있습니다. main 에 있는 이 글이 맞습니다: https://github.com/idoforgod/cys-terminal/blob/main/docs/RELEASE_NOTES_0.15.6.md

0.15.6 은 0.15.5 다음 판입니다.

이번 판에서 가장 중요한 것은 살아 있는 규칙입니다.
- 살아 있는 규칙: 좌석이 켜질 때 승인된 규칙 글을 번호를 붙여 나누어 전합니다. 제 대화로 돌아온 Claude 좌석에는 그 대화에 없는 부분만 전합니다. Claude 좌석에서는 모두 도착했는지 확인해 빠진 부분을 다시 전합니다. 다만 "너는 마스터다" 를 직접 치신 창에는, 새 창에서 치실 때마다, 처음에는 규칙 파일이 있는 곳만 알려 주고, 규칙 글은 그 창이 다시 켜질 때나 /clear 또는 대화 압축 뒤에 전합니다. 이 창은 높은 모델(Opus 5.5 이상)을 쓰시는 것을 전제로 합니다. 작은 모델은 그 파일을 읽지 않고 넘어갈 수 있습니다.
- 꺼져 있는 것: 규칙을 새 모델에 맞추어 스스로 다듬는 일은 허락하시기 전에는 꺼져 있습니다.

그 밖에 직원이 엉뚱한 대화로 돌아오던 문제를 고쳤고, 역할이 있는 Claude 좌석이 메일이나 캘린더 같은 연결 도구로 허락 없이 보내는 일을 막습니다. 마스터, 워커, Claude 검토 좌석과 기획 좌석이 `scp` 나 `curl` 같은 보내는 명령을 직접 치면 묻지 않고 나갑니다. 마스터와 워커는 `git push` 도 그렇습니다.

이 글에서 '좌석'은 일하는 AI 직원 한 자리입니다. '데몬'은 화면 뒤에서 도는 cys 프로그램입니다. '본부'는 처음부터 있는 사무실이고, '부서'는 사용자가 더 만든 사무실입니다.

## 업데이트하기 전에 읽어 주세요

- 좌석: 업데이트하면 일하던 좌석이 닫혔다가 다시 열립니다. 저장하지 않은 작업은 사라질 수 있습니다.
- 좌석 안에서 돌고 있는 다른 작업: 업데이트가 끝냅니다. 0.15.6 부터는 먼저 끝내 달라고 하고, 30초까지 기다린 뒤 끕니다. 그때는 `nohup` 으로 띄운 작업도 끝날 수 있습니다. 0.15.5 에서 올라오는 이번 한 번은 0.15.5 가 끄므로 기다리지 않습니다.
- Windows 에서는 다릅니다: 업데이트해도 좌석은 닫히지 않고 이전 버전의 데몬으로 계속 일합니다. 위쪽의 [↻ 재시작] 을 누르셔야 0.15.6 으로 바뀝니다. 그때 본부의 좌석 안에서 돌던 작업은 기다리지 않고 바로 끝납니다. 이것은 코드를 읽고 확인했고, 실제 Windows PC 에서는 해 보지 못했습니다.
- `cys run` 으로 시작한 작업: 바로 끝납니다.
- 맥의 launchd 에 직접 등록한 작업: 그대로 남습니다. 다만 그 작업이 `cys run` 을 쓰거나 cys 앱 안의 프로그램을 쓰면 끝나거나 실패할 수 있습니다.
- 좌석의 규칙 글: 0.15.6 은 처음 켜질 때 좌석이 읽는 규칙 글을 새 글로 바꿉니다. 창이나 알림은 나오지 않습니다. 직접 덧붙이거나 고쳐 쓰신 줄은 새 글 끝에 남고, 예전 글은 모두 따로 보관합니다. 우리 글의 줄을 고치거나 지우셨다면, 우리가 쓴 원래 줄도 다시 들어갑니다. 예전 글이 좋으면 이렇게 하세요. 맥의 '터미널' 앱을 열고 `/Applications/cys.app/Contents/MacOS/cys rules off --machine` 을 붙여 넣으세요. 그러면 본부와 부서가 모두 예전 글로 돌아갑니다. 규칙을 따로 켜 두신 본부나 부서만 그대로 남고, 그 이름이 나옵니다. 본부가 남으면 같은 명령을 `--machine` 없이 한 번 더 붙여 넣으세요. 부서가 남으면 그 부서의 마스터 창에 "규칙 끄기" 라고만 직접 치세요. 이 일은 마스터가 명령을 실행해야 이루어지니, 그 뒤에 그 부서의 빈 터미널 창에 `cys rules status` 를 쳐서 확인하세요. 첫 줄이 "Living rules off" 로 시작하고 그 부서의 id(예: "부서 dept-1")가 나와야 합니다. Windows 와 Linux 에서는 자비스 밖의 PowerShell 이나 터미널에 `cys rules off --machine` 을 치세요. 자비스 안에 있는 창에서 치시면 거절됩니다.
- 승인: 맥에서 이미 허락해 둔 명령은 그대로 이어집니다.

## 이번 판에 빠진 것과 한계

### 이 판에 들어 있지 않은 것

- 3D 사무실 앱: 이 판에 없습니다.
- 승인 탭: 없애려고 했지만 이 판에는 그대로 있습니다.
- 새 지시 목록: 치신 지시를 보내시는 순간 빠짐없이 적어 두는 목록은 이 판에 없습니다.
- 퇴근시킨 자리를 자동으로 다시 부르지 않게 하는 기능은 이번에도 들어 있지 않습니다.
- 지금 열려 있는 파일을 지우지 못하게 막는 기능: 이 판에 없습니다.
- 그 밖에 넣지 못한 것: 모두 '0.15.6 에 남아 있는 결함과 한계'(docs/KNOWN-FAULTS-0.15.6.md) 에 적었습니다.

### 쓸 수 있지만 한계가 있는 것

- Windows: 실제 Windows PC 에서 설치, 업데이트, 컴퓨터 다시 시작을 해 보지 못했습니다. GitHub 의 Windows 컴퓨터에서 자동 시험만 돌렸습니다.
- 이번 판에서 고친 것 가운데 여섯 가지는 Windows 에서 재지 못했습니다: 대기 메시지 다시 읽기, 비어 버린 부서 자리 다시 켜기, 시작 점검의 규칙 파일 알림, 늦게 켜진 좌석과 대화를 두 번 비운 좌석에 규칙 전하기, CSO 의 파일 쓰기 제한.
- 맥 업데이트: 이 글을 쓸 때까지, 부서가 있는 실제 맥에서 0.15.5 를 0.15.6 으로 올려 보지 못했습니다.
- 멈춰 둔 좌석: 맥에서는 0.15.5 가 직접 0.15.6 으로 바꿉니다. 그래서 0.15.6 은 바뀐 뒤에야 알릴 수 있습니다. 업데이트가 확인하다가 다른 대화로 돌아갈 좌석을 찾으면, 그 좌석은 열지 않고 멈춰 둡니다. 지우는 것은 없고, `cys status` 의 한 줄이 그 좌석을 다시 여는 명령을 알려 줍니다. Windows 에서는 그 명령을 PowerShell 에 붙여 넣으세요.
- 멈춰 두지 못하는 경우: 확인하기 전에 컴퓨터가 꺼지거나 데몬이 갑자기 끝나면, 그런 좌석도 예전 대화로 돌아갈 수 있습니다. 그때도 대화 파일은 지워지지 않습니다.
- 직접 붙인 실행 옵션: 0.15.5 는 이 옵션을 적어 두지 않으므로, 이번 한 번은 되살아나지 않습니다. Windows 에서도 되살아나지 않습니다. 값 하나라도 JSON 글이거나 상대 경로이거나, 가리키는 자리가 없어졌거나, 모두 합쳐 600바이트를 넘으면 그 좌석의 옵션은 하나도 되살리지 않습니다.
- Gemini 좌석의 대화(2026년 12월 28일 바로잡음): 맥의 Gemini 리뷰어 좌석은 닫혔다가 다시 열릴 때마다 새 대화로 시작합니다. 그 밖의 Gemini 좌석은 0.15.5 에서 올린 뒤 한 번 새 대화로 시작하고, 그 뒤로는 제 대화로 돌아오거나, 제 대화인지 확인되지 않으면 새 대화로 시작합니다. `cys status` 에 그 까닭과, 예전 대화를 직접 여는 명령이 나옵니다. Windows 에서 부서를 만들어 쓰시면 모든 Gemini 좌석이 늘 새 대화로 시작합니다.
- 하루 넘게 닫혀 있던 좌석: 자비스가 켜져 있는 동안 24시간 넘게 닫혀 있던 좌석은 스스로 열리지 않습니다. 컴퓨터가 꺼져 있던 시간은 세지 않습니다. 컴퓨터가 잠자던 시간은 셉니다. `cys status` 에 여는 명령이 나오고, `cys restore` 를 직접 치면 그런 좌석이 돌아옵니다. Windows 에서는 자비스를 켤 때마다 처음부터 다시 셉니다. 부서장 좌석까지 되살리려면 `cys restore --include-master` 를 치세요.
- 부서 알림: 부서장의 대화가 시작될 때 쌓인 알림을 전하지만, 한 번에 오래된 것부터 다섯 개까지입니다. 전하는 도중에 끊기면 같은 알림이 한 번 더 갈 수 있습니다.
- 스크립트 검사: 이 판에서는 돌지 않습니다. 셸 스크립트를 먼저 읽고 묻는 검사가 들어 있지만, 설치할 때 연결되지 않습니다. 그래서 밖으로 보내거나 지우는 스크립트도 묻지 않고 실행됩니다.
- 연결 도구 검사: 도구의 이름을 보고 판단합니다. 그래서 읽기만 하는 도구도 이름이 분명하지 않으면 멈출 수 있습니다.
- 검토 좌석의 울타리: Windows 에는 운영체제의 울타리가 없고, 웹 도구만 끕니다. Linux 에서는 커널 판에 따라 일부만 막힙니다.
- "허용" 단추와 승인 열쇠: Windows, Linux, 서명 없이 직접 만든 앱에서는 앱을 이름이나 위치로만 알아봅니다. 승인 열쇠는 맥에서도 전처럼 파일에 있습니다. 같은 사용자의 프로그램이 일부러 속이려 하면 막지 못합니다.
- Windows 의 수리: 보통 파일은 고칠 수 있지만, 시작에 꼭 필요한 파일과 안전장치 파일은 고친 것을 마지막으로 승인하는 단계가 Windows 에 아직 없습니다.
- 업데이트 뒤에 고친 규칙: 업데이트 전에 직접 덧붙이거나 고쳐 쓰신 줄은, 새 규칙이 처음 켜질 때 여쭙지 않고 그대로 이어받습니다. 그 뒤에 바뀐 글은 허락하셔야 쓰입니다. 새 규칙 글이 켜져 있는 동안 규칙 파일을 직접 고치면, 파일은 남지만 좌석은 고친 내용을 받지 못합니다. 쓰시려면 고친 파일의 이름을 붙여 마스터의 창에 "soul.md 승인" 처럼 직접 치세요. 그러면 다음에 시작하는 좌석부터 그 글을 받습니다. 이 일은 Claude 마스터의 창에서만 되고, 마스터가 명령을 실행해야 이루어집니다.
- 업데이트 실패 때: 맥에서 새 앱이 검사에 떨어지면 예전 앱이 돌아옵니다. 검사는 통과했지만 켜지지 않는 앱은 스스로 돌아오지 않습니다. 이 보호는 0.15.6 다음 업데이트부터 쓰입니다.

### 해 보지 않은 것

좌석은 제 대화로 돌아옵니다. 이 가운데 아래 네 가지는 해 보지 않았습니다.
- 예전 판에서 일하던 좌석이 업데이트를 거쳐 돌아오는 전체 과정을 한 번에 이어서 해 보지 않았습니다.
- 실제 Gemini(agy) 프로그램으로는 해 보지 않았습니다. 그 설명서에 맞추어 만든 대역으로 했습니다.
- 실제 Windows PC 에서는 해 보지 않았습니다.
- 새 데몬이 돌고 있는 예전 데몬의 자리를 넘겨받는 경우는 돌려 보지 않았습니다.

그 밖에 해 보지 않은 것입니다.
- 규칙을 새 모델에 맞추어 스스로 다듬는 일은 실제 Claude 로 처음부터 끝까지 해 보지 않았습니다.
- 마스터의 창에 "soul.md 승인" 처럼 치면 마스터가 고치신 글을 쓰게 하는 일도 실제 Claude 로 해 보지 않았습니다.
- 새 맥이나 새 사용자 계정에 처음 설치하는 것과, 앱의 업데이트 단추로 여러 번 이어서 업데이트하는 것은 시험하지 않았습니다.

## 이번 판에 들어간 것

### 좌석의 규칙 글

- 나누어 전하기: 규칙 글을 한꺼번에 넣지 않고 번호를 붙여 나누어 전합니다. 새로 시작하는 마스터, CSO, 워커가 받는 글은 전보다 짧습니다. 우리 맥의 사무실 셋에서 재니 74,864자에서 91,148자이고, 전에는 89,091자에서 148,798자였습니다. 리뷰어와 감독이 받는 글은 새 규칙 글 때문에 전보다 조금 깁니다. Claude 좌석에서는 모두 도착했는지 확인하고, 빠진 부분은 다시 전합니다.
- 설정 파일의 새 항목: 규칙을 나누어 전하려고, Claude 로그인 폴더의 `settings.json` 에 항목 일곱 개를 더합니다. 넷은 시작할 때 규칙을 전하고, 셋은 규칙이 도착했는지 살핍니다. 직접 해 두신 설정은 그대로 둡니다. 읽기 전용으로 해 두신 파일에도 이 항목이 들어갈 수 있습니다.
- 부서: 새 규칙 글이 켜져 있으면 부서의 좌석도 본부의 규칙 글을 받습니다. 업데이트하기 전에 부서의 규칙 파일에 직접 적어 두신 줄이 있으면 그 부서는 본부와 따로 자기 규칙 글을 쓰고, 그 줄도 계속 전달됩니다. 그런 부서에는 본부에서 고친 규칙이 전달되지 않습니다. 다른 부서는 본부의 규칙 글을 함께 쓰므로, 업데이트한 뒤에는 규칙을 본부의 규칙 파일에서 고치세요. 그 부서의 파일에만 적으신 줄은 전달되지 않습니다.
- 보거나 끄기: `cys rules status` 가 상태를 보여 주고, `cys rules check` 가 승인된 글과 같은지 말해 줍니다. `cys rules on` 과 `cys rules off` 는 지금 하고 있는 대화를 바로 바꾸지 않습니다. 좌석이 다음에 켜질 때, 또는 Claude 가 긴 대화를 스스로 줄일 때 적용됩니다. 껐다가 다시 켜면 새 글이 돌아옵니다.
- 바뀐 곳을 보고 되돌리기: 새 규칙 글이 켜진 뒤에 자비스가 스스로 바꾼 규칙 파일은 `cys rules renewal status` 가 이름으로 보여 줍니다. 본부에서 `cys rules undo` 를 치면 규칙 글의 마지막 변경 하나를 되돌립니다.
- 스스로 다듬기: 한 역할의 좌석이 모두 다른 모델로 바뀌면, 자비스가 우리가 쓴 규칙 줄을 그 모델로 시험하고 다듬을 수 있습니다. 여기에는 Claude 사용량이 들기 때문에, 자비스가 쓰기 전에 한 번 먼저 여쭙습니다. 답하지 않으시면 이 일에는 조금도 쓰지 않고, 새 규칙은 그대로 켜져 있습니다. 허락하시면 Claude 에게 묻는 횟수는 한 번 다듬을 때 30번, 7일 동안 모두 60번까지입니다. 자비스가 볼 수 있는 한, 한 주 사용량의 60%를 넘긴 주에는 묻지 않습니다. 이것이 한 주 사용량의 몇 %인지는 재지 않았습니다. Codex 사용량은 여기에 쓰지 않습니다. 화면에는 보이지 않고, 30분 동안 아무도 글자를 치지 않았을 때만 시작합니다. 마스터의 창에 다른 말 없이 "규칙 다듬기 허락" 또는 "규칙 다듬기 중지" 라고만 치시면 언제든 바꿀 수 있습니다.

### 좌석과 대화

- 좌석의 로그인 폴더: 좌석마다 쓰는 로그인 폴더를 적어 두고, 되살릴 때도 그 폴더로 엽니다. 처음 켜질 때 예전 기록을 대화 파일이 있는 폴더로 한 번 바로잡습니다. 기록이 부서의 폴더와 다른데 대화 파일을 찾지 못하거나 읽지 못하면, 그 좌석을 열지 않고 `cys status` 에 보여 줍니다.
- 로그인 폴더 고르기: 좌석을 여는 명령에 `--config-dir` 과 폴더를 붙이면, 그 Claude 좌석은 정하신 로그인 폴더를 씁니다.
- 빈 대화로 돌아오던 좌석: 업데이트나 다시 시작 뒤 빈 대화로 돌아오던 경우 가운데 찾아낸 것들을 고쳤습니다.
- 그래도 빈 대화로 시작했을 때: 저장된 대화가 있는데도 Claude 좌석이 빈 대화로 시작하면 알림으로 알려 드립니다. 저장된 대화로 켜지다가 바로 끝난 좌석도 빈 대화로 한 번 더 켭니다. 그 알림과 `cys status` 에 예전 대화를 되살리는 명령이 나옵니다.
- 미리 확인하기: `cys restore-check` 가 다른 대화로 돌아갈 Claude 좌석과, 제 대화로 다시 여는 명령을 알려 줍니다. 0.15.6 부터는 업데이트나 다시 시작을 누르실 때 그런 좌석이 있으면 앱이 묻습니다. 이 확인은 "너는 마스터다" 를 한 번 치신 뒤부터 됩니다. 그 전에는 재지 못했다고 답하고, 앱도 묻지 않습니다.
- 좌석이 기억하는 대화: 기록이 실제 대화와 다르면 1분쯤 지켜본 뒤 스스로 바로잡습니다. 다른 좌석이 그 대화를 쓰고 있거나 확인되지 않으면 고치지 않습니다. 이것도 "너는 마스터다" 를 한 번 치신 뒤부터 됩니다.
- 이어서 시작: 자비스나 창이 갑자기 꺼진 뒤 Claude 좌석을 다시 열면, 저장된 대화가 이어집니다. `cys launch-agent` 에 `--fresh` 를 붙이면 빈 대화로 시작합니다. 일부러 닫은 좌석은 전처럼 빈 대화로 시작합니다.
- 기억을 비우기 전의 확인: 그 좌석이 자기 파일에 저장했는지 먼저 봅니다. 저장한 글이 크게 줄어 있으면 비우지 않고 그 좌석에 알립니다. 부서장이나 CSO 가 `cys cycle-agent` 로 비울 때만 확인합니다. 창에 직접 치신 `/clear` 는 확인하지 않습니다.
- 직접 붙인 실행 옵션: Claude 좌석을 손으로 열 때 붙인 `--settings`, `--setting-sources`, `--add-dir`, `--mcp-config`, `--plugin-dir` 는 되살릴 때 다시 붙입니다.
- 로그인 파일: 0.15.5 에는 Windows 에서 로그인 파일을 부서마다 복사하는 선택 기능이 있었습니다. 기본은 꺼짐이었고, 이제 없앴습니다.
- 역할마다 좌석 하나: 되살릴 때 역할마다 좌석을 하나만 엽니다. 되살리기가 두 번 겹쳐도 같은 좌석을 두 번 켜지 않습니다.
- 좌석을 되살린 뒤의 알림: 되살리는 명령이 끝났다는 것만으로 돌아왔다고 하지 않습니다. 실패한 부서와 결과를 확인하지 못한 부서를 따로 세어 보여 줍니다.
- Codex 좌석: 자기 탭을 가지며, 그 좌석이 부른 명령도 자기 부서에 닿습니다.
- 맥의 Codex 좌석: Codex 가 켜질 때 터미널에 스스로 보내는 답을 쓰다 만 글로 여겨 메시지가 기다리던 일을 고쳤습니다.
- 같은 역할을 두 번 열 때: `cys launch-agent` 는 이미 있는 좌석을 닫지 않고, 일하고 있는 좌석에 글자를 넣지 않습니다.
- 끝난 좌석을 다시 켤 때: 부서장이 자기 부서에서 프로그램이 끝난 좌석을 다시 켜면, 그 좌석이 자기 역할의 글을 받고 돌아옵니다. 전에는 받지 못했습니다. Windows 에서는 자비스가 그 좌석의 로그인 폴더를 넣어 연 창에서만 됩니다.
- 끝난 프로그램의 마지막 글: Windows 에서 프로그램이 끝날 때 마지막 글까지 화면에 옮긴 뒤 닫습니다.
- 좁은 창: 창을 좁혀도 한 줄은 80칸 아래로 줄지 않습니다. 가려진 부분은 옆으로 밀거나 Shift 를 누른 채 휠을 돌려서 봅니다.

### 부서

- 부서 하나만 다시 시작: 작업 목록의 부서 줄에 「다시 시작」 단추가 생겼습니다. 그 부서의 일만 저장하고 다시 켜며, 다른 부서는 그대로 일합니다. 꺼진 부서에는 「켜기」 단추가 나옵니다.
- 업데이트 뒤의 표시: 상태줄의 표시를 누르면 부서 목록이 열리고, 다시 시작되는 것은 없습니다. 본부는 위쪽 [↻ 재시작] 단추로 다시 시작하며, 이 단추는 모든 부서도 함께 다시 시작합니다.
- 맥의 부서: 부서마다 macOS 서비스가 하나씩 생깁니다. 부서가 갑자기 꺼지면 본부가 정해진 횟수 안에서 다시 켭니다. 30분 안에 세 번 다시 켰는데도 또 꺼지면 더 켜지 않고, 알림으로 한 번 알려 드립니다. 그때는 앱에서 그 부서를 켜 주세요. 지운 부서는 다시 켜지 않습니다.
- 꺼진 부서: 부서가 꺼져 있어도 그 부서에 있어야 할 좌석의 목록은 남습니다. 읽을 수 없는 부서도 승인 화면에서 사라지지 않고, 마지막으로 확인한 수가 남습니다. 돌고 있는 부서가 부서 목록에서 빠지면, 자비스가 스스로 다시 넣습니다. 직접 지우신 부서는 다시 넣지 않습니다. 작업 목록에는 읽을 수 없는 부서가 노드 0 으로 나옵니다. 맥에서 부서를 정상으로 끄면 승인 화면의 수는 남지 않습니다.
- 부서의 빈 창: 프로그램이 끝나고 빈 창만 10분 넘게 남은 부서의 자리는 이제 빈자리로 봅니다. 자비스가 새 창에서 그 좌석을 다시 켭니다. 6시간에 세 번까지입니다. 마스터, CSO, 워커와 Gemini, Codex 검토 좌석만 그렇습니다. 다른 워커가 살아 있으면 worker-2 같은 자리는 다시 켜지 않습니다.
- 지운 부서의 요청: 지우신 부서의 요청에 답하시면, 답을 보내지 않고 지운 부서라고 알려 드립니다.
- 수리 되돌리기: 명령 팔레트의 "직전 수리 되돌리기" 는 선택한 부서의 가장 최근 수리를 먼저 보여 주고, 확인하신 그 수리만 되돌립니다. 그 사이에 파일이 바뀌었으면 아무것도 바꾸지 않습니다.
- 부서를 끌 때: 맥과 Linux 에서 부서 도구는 45초까지 기다린 뒤에 강제로 끕니다. 0.15.5 에서는 1.8초였습니다.
- 부서 알림: 쌓인 알림을 부서장의 대화가 시작될 때 전하며, Windows 에서도 같습니다. Claude 부서장에게만, 그 부서의 알림 폴더에 있는 것만 전합니다. 몇몇 도구가 다른 폴더에 적은 알림은 전하지 않습니다.
- 감독 좌석: 저절로 열리지 않습니다. 쓰시려면 감독 좌석을 둘 부서에서, AI 가 돌고 있지 않은 빈 터미널 창에 `cys launch-agent --role overseer --agent claude` 를 치세요. 부서의 설정이 다른 모델을 정해 두어도 Haiku 5.5 로 시작합니다. 읽을 것이 있는데 답이 없으면 30분 뒤에 한 번 더 깨우고, 그다음에는 6시간마다 깨웁니다.
- 오피스 탭의 작업판: 좌석들이 실제로 적은 작업이 나옵니다. 전에는 다른 폴더를 보고 있었습니다. 본부의 작업만 나오고, 부서의 작업은 나오지 않습니다.

### 메시지

- 긴 제목: 제목이 입력칸 윗줄을 채운 Claude 좌석에도 메시지가 들어갑니다. 제목에 그림 문자, 화살표, 태국 글자가 있어도 들어가고, `/exit` 같은 명령도 차례대로 들어갑니다.
- 사용 한도 창: Claude 가 사용 한도 창이나 결제 창을 띄운 동안, 자비스가 스스로는 그 창에 글자도 Enter 도 넣지 않습니다. 자비스는 이 창들을 화면의 글귀로 알아보므로, Claude 가 글귀를 바꾸면 알아보지 못할 수 있습니다. 돈이 드는 선택도 있으니, 직접 골라 주세요.
- 승인 문구: 화면에 남은 "Do you want to proceed" 라는 글자 때문에 쉬고 있는 Claude 좌석의 메시지가 막히던 일을 고쳤습니다. Claude 가 쉬고 있다는 제목을 보이는 동안만 그렇습니다. 화면에 "1. Yes" 같은 줄이 보이면 여전히 기다립니다. 승인을 기다린다는 알림도 화면의 글을 그대로 옮겨 적지 않으므로, 그 알림을 받은 좌석이 기다리는 것으로 잘못 알려지지 않습니다.
- 느낌표로 시작하는 글: 좌석이 다른 좌석에 보내는 글이 `!` 로 시작하면 전하지 않고 보낸 쪽에 알립니다. 받는 창이 그런 글을 컴퓨터 명령으로 실행했기 때문입니다. 주인이 직접 치는 글은 그대로입니다.
- 읽을 수 없는 대기 메시지: 켜질 때 저장된 대기 메시지를 확인하지 못하면, 스스로 보내지 않고 따로 보관합니다. `cys status` 가 보관한 사실을 알려 줍니다.
- 꺼진 좌석의 대기 메시지: 좌석이 꺼져도 그 앞에서 기다리던 메시지를 지우지 않고, 같은 역할의 다음 좌석에 넘깁니다. 업데이트나 다시 시작 뒤에 그 좌석이 아직 열리지 않았으면, 열릴 때까지 기다렸다가 차례대로 전합니다. 10분이 지나도 좌석이 없으면 부서장에게 한 번 알립니다. 직접 닫으신 좌석의 메시지는 넘기지 않고, 다음 줄의 파일에 남깁니다.
- 지워진 대기 메시지: 좌석 앞에서 기다리던 메시지를 전하지 않고 지울 때는, 먼저 그 글 전체를 파일에 남깁니다. 본부의 파일은 `~/.cys/state/dropped-delivery-base.jsonl` 이고, 부서의 파일은 같은 폴더에 있으며 이름이 `dropped-delivery-` 로 시작합니다. 맥과 Linux 에서는 이 컴퓨터의 다른 사용자가 읽을 수 없습니다. 자비스는 이 메시지를 스스로 되돌려 주지 않고, 파일의 크기도 제한하지 않습니다. 필요 없으면 이 파일들은 지우셔도 됩니다.
- 막힌 입력칸: 쓰다 만 글이 없는데도 있는 것으로 여겨 기다리는 좌석은, 명령 팔레트의 "Reset pending-input record" 로 풀 수 있습니다.
- 입력칸에 남은 메시지: 맥과 Linux 에서, 자비스가 보낸 글이 입력칸에 그대로 남아 있고 그 뒤에 아무것도 입력되지 않았으면 Enter 를 한 번 더 보냅니다.
- 질문 창에 막힌 메시지: 맥과 Linux 에서, 질문 창 때문에 Enter 가 막혀 입력칸에 남은 좌석의 메시지는 창이 닫힌 뒤 Enter 를 한 번 보내 전합니다. 그 사이 입력칸이 바뀌었거나 창이 10분 넘게 열려 있으면 보내지 않고, 보낸 좌석에 알립니다.
- 예약 작업: 명령을 실행하는 예약 작업은, 앞의 것이 아직 돌고 있으면 그 차례를 건너뜁니다. 자비스에 들어 있는 작업은 앞의 것이 10분 가까이 돌고 있으면 새로 하나를 시작합니다.

### 안전장치

- 규칙 글을 고치라는 허락: 0.15.0 부터는, 좌석이 보낸 글이 사용자의 허락으로 잘못 세어질 수 있었습니다. 이제는 앱의 창에 직접 치고 Enter 로 보내신 글만 허락으로 칩니다. 내 계정으로 도는 프로그램이 규칙 파일을 직접 고치는 것까지 막지는 못합니다.
- 밖으로 보내는 스크립트: 이 판에서는 검사하지 않습니다. 이 글에는 처음에 셸 스크립트를 먼저 읽고, 멈추고, 묻는다고 적혀 있었습니다. 그 말은 맞지 않았습니다.
- 지우는 명령: 홈 폴더의 공용 캐시(`~/.cache`, `~/.npm` 등)를 지우는 명령은 좌석이 직접 쳐도 막습니다. 맥에서는 돌고 있는 프로그램이 쓰는 Rust 빌드 폴더를 지우는 명령도 막습니다. 역할이 있는 Claude 좌석이 직접 친 `rm -r`, `--force` 를 붙인 uv 와 npm 의 캐시 비우기, `cargo clean` 만 봅니다. `find -delete`, Python, 스크립트 안에 적힌 명령은 보지 못합니다. Windows 에서는 공용 캐시 안의 폴더 하나(`~/.cache/uv` 등)나 `/c/` 로 적은 캐시 폴더를 지우는 명령을 놓칠 수 있습니다.
- 연결 도구: 메일, 캘린더, 문서 같은 연결 도구로 보내거나 고치거나 공유하는 일은 허락이 있어야 합니다. 허락은 그 도구 하나에 30분 동안 쓰입니다. 검토 좌석, CSO 좌석, 기획 좌석은 허락이 있어도 보내지 못하고, 정해진 읽기 도구만 씁니다. 부서장은 `cys connector allow` 로 읽기 도구를 하나씩 더 열 수 있습니다. 이 검사와 바로 위의 지우는 명령 검사는 역할이 있는 Claude 좌석에만 있습니다. "너는 마스터다" 를 치기 전의 창과 Codex, Gemini 좌석에는 없습니다. 나중에 더한 로그인 폴더의 좌석에는 다음 판부터 붙습니다. Windows 에서는 재지 못했습니다.
- Slack 과 Discord 연결: 연결을 멈추는 `cys channel stop`, 모두 잠그는 `cys channel lockdown`, 원격 승인을 끄는 `cys channel allow-remote-approve --off` 는 실제로 저장된 뒤에만 됐다고 답합니다. 저장하지 못했으면 오류를 말합니다.
- 검토 좌석의 울타리: 검토 좌석은 다른 좌석에 명령을 치거나, 새 창을 열거나, 주인 대신 답할 수 없습니다. 맥에서는 Codex 와 Gemini 검토 좌석이 운영체제의 울타리 안에서 돌며, 정해진 곳에만 쓰고 자기 모델의 서버에만 닿습니다. 울타리를 세울 수 없으면 그 좌석은 시작하지 않고 이유를 말합니다.
- "허용" 단추: 주인으로 답하는 일은 이제 자비스 앱만 할 수 있습니다. 앱인 척하는 다른 프로그램은 거절되고 기록에 남습니다. 서명된 앱인데도 거절되면, 거절하는 글에 적힌 자리에 `any-app` 이라는 빈 파일을 만들고 데몬을 다시 시작하세요.
- 승인: 자비스가 스스로 서명했다고 적어 둔 승인만 인정합니다. 서명 없이 손으로 적어 넣은 승인은 거절됩니다.
- 멈춘 일 보기: `cys refusals list` 가 검사들이 무엇을 몇 번 막았는지 보여 줍니다.
- 지시의 번호: 본부가 사용자의 지시를 부서에 내려보낼 때, 어느 지시에서 나온 것인지 번호나 이유를 적어야 보내집니다. 지시 글이 "[CEO 지시" 나 "[CEO handdown" 으로 시작할 때만 확인합니다.
- 끝났다는 보고: 지시의 기록에는 남은 일이 있는데 보고서에 그 말이 없으면, 부서장이 그 지시를 '완료' 로 닫지 못하게 멈춥니다. 보고서에 적거나 이유를 남기면 닫을 수 있습니다. '완료' 로 닫을 때만 확인합니다. 답함이나 미룸으로 닫거나 채팅에서 끝났다고 말하면 확인하지 않습니다.

### 업데이트와 설치

- 맥 업데이트: 새 앱을 옆에 풀어 검사한 뒤에 바꾸고, 새 앱이 켜져 검사를 마칠 때까지 예전 앱을 둡니다. 이 방법은 0.15.6 다음 업데이트부터 쓰입니다.
- 승인하신 수리: 업데이트는 쓰고 있는 수리를 새 파일에 합치거나 그대로 둡니다. 합칠 수 없으면 새 파일을 쓰고, 고친 사본을 옆에 둡니다. 어느 파일인지와 다시 넣는 명령은 `cys repair list` 가 보여 줍니다.
- Windows 설치: 설치 프로그램이 cys 폴더를 내 계정의 PATH 맨 끝에 더해, 새 터미널에서 `cys` 명령을 쓸 수 있습니다. 이것은 코드를 읽고 자동 시험으로만 확인했고, 실제 Windows PC 에서는 아직 확인하지 못했습니다. 되돌리려면 앱을 지우기 전에 `cys path-repair undo` 를 치세요. 앱을 지우면 예약 작업 `cysd` 도 지웁니다.
- Windows 의 데몬: 데몬이 갑자기 끝나던 원인 하나를 고쳤습니다. 실제 Windows PC 에서는 아직 확인하지 못했습니다.
- Claude 설치 창: [CLI 설치] 창에서 Claude 를 설치하면, 빈 터미널 하나에 Claude 를 시작하는 줄을 한 번 대신 칩니다. 이 줄은 Claude 가 허락을 묻지 않는 방식으로 시작하며, 창이 미리 그렇게 말합니다. 싫으시면 Claude 칸의 체크를 푸세요. 0.15.6 부터 Windows 에서도 이렇게 합니다. 설치가 끝난 뒤 18초쯤 안에 쉬는 터미널이 없으면 치지 않습니다.
- 꺼진 데몬: 일반 `cys` 명령은 더는 꺼진 데몬을 스스로 켜지 않습니다. 그때는 무엇을 하면 되는지 한 줄로 말하고 종료 코드 69 로 끝납니다. 앱을 열거나 `cys daemon start` 를 치세요. `CYS_NO_AUTOSTART` 는 이제 효과가 없습니다.

## 알려진 결함

아래 결함은 이 판에 남아 있습니다. 전체 목록은 '0.15.6 에 남아 있는 결함과 한계'(docs/KNOWN-FAULTS-0.15.6.md) 에 있습니다.
- Codex 직원과 Esc: 0.15.6 에서 새로 생긴 결함입니다. Codex 직원의 창에서 Enter 로 글을 보내시고 곧바로 Esc 를 누르시면, 그 직원에게 가는 메시지가 기다릴 수 있습니다. 그 창에서 Enter 를 한 번 더 누르세요. 그래도 기다리면 명령 팔레트(맥은 ⌘K)에서 "Reset pending-input record" 가운데 그 직원의 줄을 고르세요.
- 지시 목록: 직접 치신 지시가 지시 목록에서 빠질 때가 있습니다. 중요한 지시는 부서장에게 목록에 있는지 물어보고, 없으면 다시 말씀해 주세요.
- 폴더 이름의 대문자와 소문자: 디스크가 대문자와 소문자를 구별하고, 대소문자만 다른 같은 이름의 폴더가 둘 있으면, 쓰기를 막는 장치가 둘을 같은 폴더로 봅니다. 그런 이름의 폴더를 만들지 마세요.
- Codex 좌석의 규칙: 이제 Codex 자신의 기록에 규칙이 들어 있을 때만 시작이 확인된 것으로 칩니다. Windows 와, 그 기록이 보이지 않는 Linux 에서는 "not measured"(재지 못함)라고 적고 확인되지 않은 시작으로 남깁니다. 시작이 실패했다는 뜻은 아닙니다. 그런 좌석에는 처음에 "무슨 규칙을 받았는지" 물어보고, 받지 못했으면 다시 여세요. 이것은 대역 프로그램으로 확인했고, 실제 Codex 로는 이 판에서 해 보지 못했습니다.

## 측정 결과

자동 시험의 결과는 GitHub 에 있는 이 판의 실행 기록(Actions)에서 보실 수 있습니다. Windows 시험 가운데 일부는 실패해도 출시를 막지 않습니다. 실패하면 그 기록에 나옵니다. 내려받은 파일이 원본과 같은지는 릴리스에 함께 올린 `SHA256SUMS.txt` 로 확인하실 수 있습니다.

## 되돌리기

문제가 있으면 맥에서는 아래 순서로 0.15.5 로 돌아갑니다. 자세한 안내는 docs/GOING-BACK-0.15.6.md 에 있습니다.
1. 맥의 '터미널' 앱을 열고 `/Applications/cys.app/Contents/MacOS/cys rules off --machine` 을 붙여 넣으세요. 그러면 본부와 부서가 모두 예전 글로 돌아갑니다. 규칙을 따로 켜 두신 본부나 부서만 그대로 남고, 그 이름이 나옵니다. 본부가 남으면 같은 명령을 `--machine` 없이 한 번 더 붙여 넣으세요. 부서가 남으면 그 부서의 마스터 창에 "규칙 끄기" 라고만 직접 치세요. 이 일은 마스터가 명령을 실행해야 이루어지니, 그 뒤에 그 부서의 빈 터미널 창에 `cys rules status` 를 쳐서 확인하세요. 첫 줄이 "Living rules off" 로 시작하고 그 부서의 id(예: "부서 dept-1")가 나와야 합니다. Windows 와 Linux 에서는 자비스 밖의 PowerShell 이나 터미널에 `cys rules off --machine` 을 치세요. 자비스 안에 있는 창에서 치시면 거절됩니다. 이 단계를 빼면 0.15.5 에서도 본부 좌석은 0.15.6 의 규칙 글을 받습니다.
2. 앱을 끄고, 예전 앱의 이름을 바꾼 뒤, 0.15.5 앱을 응용 프로그램 폴더에 넣고 엽니다. 상태줄에 "세션 보존 중" 이 보이면 누르고 "교대" 를 누릅니다. 다시 열리지 않는 좌석이 있을 수 있고, 하던 대화가 아니라 새 대화로 열릴 수도 있습니다. 대화 파일은 남습니다. 다시 열리지 않은 좌석이 있으면 그 부서의 마스터에게 그 좌석을 다시 띄우라고 하세요.
3. 새 창에서 `cys init-pack --force` 를 치고, 부서가 있으면 부서 탭마다 한 번씩 더 칩니다. 이 단계를 빼면 메일이나 캘린더 같은 연결 도구가 막혀 있습니다. 0.15.6 에서 새로 만든 부서의 좌석은 이 단계를 마친 뒤에 켜집니다.
4. 0.15.5 에 있는 동안 새로 허락하신 명령은, 다시 0.15.6 으로 올라간 뒤에 한 번 더 허락하셔야 합니다. 끄신 새 규칙 글도 그때 저절로 켜지지 않으니, 쓰시려면 `cys rules on --machine` 을 치세요. 따로 끄신 본부나 부서는 꺼진 채로 남습니다. 거기서는 `cys rules on` 을 치세요.
5. 부서 목록에 있는데 꺼져 있던 부서는 스스로 켜질 수 있습니다.

이 순서의 단계는 맥에서, 따로 만든 시험용 홈에 진짜 Claude 대신 시험용 프로그램을 넣고 명령으로 해 보았습니다. 내려받기, 앱 자체와 그 창과 단추, 그리고 Windows 는 해 보지 못했습니다. 해 본 판은 공개된 0.15.5 와, 맥에서 0.15.6 과 똑같이 움직이는 빌드입니다.

## 윈도우 스마트 앱 컨트롤(SAC)과 코드 서명

<!-- cys-win-sac: unsigned -->
**Windows 스마트 앱 컨트롤(SAC):** 이 판의 cys 설치 파일과 cys 실행파일은 코드 서명이 없습니다. 스마트 앱 컨트롤이 켜진 PC에서는 실행이 막힐 수 있으며, 이 판은 스마트 앱 컨트롤 적용 PC에서 검증하지 않았습니다.
**Windows Smart App Control:** this release's cys installer and cys executables are not code-signed. They may be blocked on PCs with Smart App Control on, and this release was not verified on a Smart App Control PC.

---

# cys 0.15.6 Release Notes (English)

This text was corrected after the tag v0.15.6 was set. The file of the same name at that tag and in the source archives contains sentences that are not true. This one, on main, is right: https://github.com/idoforgod/cys-terminal/blob/main/docs/RELEASE_NOTES_0.15.6.md

0.15.6 follows 0.15.5.

The most important thing in this release is the living rules.
- Living rules: at its start a seat gets the approved rules in numbered parts; a Claude seat that comes back in its own conversation gets only the parts missing there. For Claude seats Javis checks that all of them arrived and gives a missing part again. Only the window in which you type "너는 마스터다" ("you are the master") is different: each time you type it in a new window, that window is at first only told where the rule files are, and it gets the parts when it starts again, or after /clear or a compaction. This window is meant for a high model (Opus 5.5 or higher). A small model may skip those files.
- Switched off: Fitting the rules to a new model by itself is off until you allow it.

It also repairs cases in which a worker came back in the wrong conversation, and it stops Claude seats with a role from sending through connected tools such as mail or calendar without your yes. When a master, a worker, or a Claude reviewer or planner seat types a sending command such as `scp` or `curl`, it goes out without a question. For a master and a worker the same goes for `git push`.

In this text a "seat" is the place of one AI worker. The "daemon" is the cys program that runs behind the screen. The "head office" is there from the start, and a "department" is one that you added.

## Read This Before You Update

- Seats: an update closes the working seats and opens them again. Work that was not saved can be lost.
- Other jobs that still run inside a seat: the update ends them. From 0.15.6 on they are asked to end first, and after up to 30 seconds they are ended. A job started with `nohup` can end then, too. In this one step from 0.15.5, 0.15.5 does the stopping and does not wait.
- On Windows it is different: the update does not close the seats; they go on working under the daemon of the old version. Only the button [↻ 재시작] (restart) at the top changes them to 0.15.6. Jobs that run inside the seats of the head office then end at once, without waiting. We read this in the code; it was not tried on a real Windows PC.
- Jobs started with `cys run`: they end at once.
- Jobs you registered yourself with launchd on a Mac: they stay. But if such a job uses `cys run` or a program inside the cys app, it can end or fail.
- The rules of the seats: when 0.15.6 starts for the first time, it replaces the rule texts that the seats read with new ones. No window and no notice tells you. Lines that you added or rewrote stay at the end of the new text, and all of the old text is kept aside. If you changed or deleted one of our lines, our own line comes back as well. If you prefer the old text, do this. Open the Mac's Terminal app and paste `/Applications/cys.app/Contents/MacOS/cys rules off --machine`. Then the head office and the departments all go back to the old texts. Only the head office or a department for which you switched the rules on by itself stays as it is, and its name is shown. If it is the head office, paste the same command once more without `--machine`. If it is a department, type only "규칙 끄기" (rules off) yourself in the window of that department's master. The master has to run the command for it, so type `cys rules status` afterwards in an empty terminal window of that department. The first line must begin with "Living rules off" and show the id of that department (such as "부서 dept-1"). On Windows and Linux type `cys rules off --machine` in a PowerShell or terminal window outside Javis. In a window inside Javis the command is refused.
- Approvals: on a Mac, commands you already allowed stay allowed.

## What Is Not in 0.15.6 and Known Limits

### Not in 0.15.6

- The 3D office app: it is not in this release.
- The approval tab: we meant to remove it, but it is still there in this release.
- A new list of orders: a list that writes down each order at the moment you send it is not in this release.
- Still missing: a seat that was sent home can be called back by an automatic path.
- A guard against deleting a file that is open right now: it is not in this release.
- What else is missing: all of it stands in "Faults and Limits That Remain in 0.15.6" (docs/KNOWN-FAULTS-0.15.6.md).

### Known Limits of What Is in 0.15.6

- Windows: install, update and a restart of the computer were not tried on a real Windows PC. Only the automatic tests ran, on Windows machines at GitHub.
- Six repairs of this release were not measured on Windows: reading waiting messages again, restarting a department seat that stands empty, what the start check says about rule files, the rules for a seat that starts late or is cleared twice, and the limit on which files the CSO may write.
- Update on a Mac: when this was written, the update from 0.15.5 to 0.15.6 had not been tried on a real Mac with departments.
- Held seats: on a Mac 0.15.5 itself does the step to 0.15.6. So 0.15.6 can tell you only after the change. If the check during the update finds a seat that would go back to another conversation, that seat is held and not opened. Nothing is deleted, and one line in `cys status` gives the command that opens the seat again. On Windows, paste that command into PowerShell.
- When a seat is not held: if the computer goes off or the daemon stops suddenly before the check, such a seat can go back to an older conversation. Its conversation file is not deleted then either.
- Options you gave a seat yourself: 0.15.5 does not write them down, so they do not come back this one time. They do not come back on Windows either. If one value is JSON text or a relative path, if the place it names is gone, or if together they are longer than 600 bytes, none of that seat's options comes back.
- Conversations of Gemini seats (corrected on 28 December 2026): on a Mac a Gemini reviewer seat starts with a new conversation each time it was closed and opens again. Any other Gemini seat starts with a new conversation once after the update from 0.15.5. After that it comes back in its own conversation, or starts a new one when that is not proven. `cys status` shows the reason and the command that opens an old conversation by hand. On Windows every Gemini seat always starts a new one if you have departments.
- Seats closed for more than a day: a seat that was closed for more than 24 hours while Javis was running does not open by itself. Time in which the computer was off does not count. Time in which the computer slept does count. `cys status` shows the command that opens it, and typing `cys restore` yourself brings such seats back. On Windows the count begins again each time Javis starts. To bring back the head's seat as well, type `cys restore --include-master`.
- Department notices: waiting notices are delivered when the head's session starts, but at most the five oldest at a time. If the delivery is cut off after sending, the same notice can come once more.
- The script check: it does not run in this version. A check that reads shell scripts and asks first is there, but the installation does not connect it. So a script that sends something out or deletes something runs without a question.
- The check of connected tools: it goes by the name of the tool. So a tool that only reads can be stopped too when its name does not say so clearly.
- The fence around reviewer seats: Windows has no fence of the operating system, only the web tools are switched off there. On Linux only a part is held, depending on the version of the kernel.
- The "Allow" button and the approval key: on Windows, on Linux and in an app built without a signature, the app is recognised only by its name or place. The approval key stays in a file as before, on a Mac too. A program of the same user that sets out to get around this can do so.
- Repairs on Windows: ordinary files can be repaired, but for files needed at the start and for safety files the last step, your approval of the repair, is not possible on Windows yet.
- Rules you change after the update: lines you added or rewrote before the update are taken over as yours at the first start with the new rules, without a question. What is changed after that waits for your word. While the new rule texts are on, a change you make in a rule file stays in the file, but the seats do not get it. To put it to use, type "approve" and the name of the file in the master's window, such as "approve soul.md". Seats that start after that get the text. This works in the window of a Claude master only, and the master has to run the command for it.
- When an update fails: on a Mac the old app comes back if the new one does not pass the check. An app that passes the check but does not start is not replaced by itself. This protection works from the update after 0.15.6 on.

### Not Tried

A seat comes back in its own conversation. Of this, four things were not tried.
- The whole way in one go: a seat that works in the old version, the update, and its return.
- The real Gemini (agy) program: a stand-in made after its manual was used.
- On a real Windows PC.
- A new daemon that takes the place of a running old one.

Not tried either:
- Fitting the rules to a new model by itself: not from start to end with a real Claude.
- That the master puts a rule file you changed to use when you type "approve soul.md": not with a real Claude.
- Not tried on a fresh Mac or in a new user account: a first installation, and repeated updates with the button in the app.

## What Is in 0.15.6

### The Rules of the Seats

- In parts: the rules are given in numbered parts, not all at once. A master, a CSO and a worker that start new get less text than before: on our Mac, in three offices, 74,864 to 91,148 characters, against 89,091 to 148,798 before. A reviewer and an overseer get a little more text than before, because of the new rules. For Claude seats Javis checks that every part arrived and gives a missing part again.
- New entries in the settings file: to bring the rules in parts, seven entries are added to `settings.json` in the Claude login folder: four give the rules at the start, three look whether they arrived. Your own settings stay. The entries can also be added to a file that you made read-only.
- Departments: while the new rule texts are on, the seats of a department get the rules of the head office too. If you had written lines of your own into a rule file of a department before the update, that department keeps a set of rule texts of its own, and those lines are still delivered. Rules that you change in the head office do not reach such a department. Every other department shares the rule texts of the head office: after the update, change the rules in the rule files of the head office. A line that you write only into the files of such a department is not delivered.
- See it or switch it off: `cys rules status` shows the state, and `cys rules check` says whether the files are the approved text. `cys rules on` and `cys rules off` do not change a running conversation at once. They take effect when the seat next starts, or when Claude shortens a long conversation by itself. Switched off and on again, the new text comes back.
- See what changed and take it back: `cys rules renewal status` names the rule files that Javis changed by itself after the new rules came on. `cys rules undo`, typed in the head office, takes back the last change of the rule texts.
- Fitting by itself: when all seats of a role run on another model, Javis can test our own rule lines with that model and fit them to it. This uses your own Claude usage, so Javis asks you once before it uses any. Without an answer nothing is used for this, and the new rules stay on. With your yes it asks Claude at most 30 times in one run and at most 60 times in seven days. As far as Javis can see it, it asks nothing in a week where you have used more than 60%. How many percent of a week this is, we have not measured. It uses none of your Codex usage. It does not show on the screen, and it starts only when nobody has typed for 30 minutes. You can change this at any time: in the master's window, type just "rules fitting yes" or "rules fitting no", with no other words.

### Seats and Conversations

- A seat's login folder: Javis writes down the login folder of each seat and uses it again when it brings the seat back. At the first start it puts old records right once, to the folder that holds the conversation file. If a record names another folder than the department's and the conversation file cannot be found or read, the seat is held and shown by `cys status`.
- Choosing the login folder: if you add `--config-dir` and a folder to the command that opens a seat, that Claude seat uses the login folder you chose.
- Seats that came back empty: we repaired the cases we found in which a seat came back in an empty conversation after an update or a restart.
- When a seat still starts empty: if a Claude seat starts with an empty conversation although a saved one exists, a notice tells you. A seat that ends at once while it opens its saved conversation is started once more with an empty one. The notice and `cys status` show the command that brings the old conversation back.
- Check before you update: `cys restore-check` names the Claude seats that would come back in another conversation, and the command that opens each one in its own. From 0.15.6 on the app asks you when you press update or restart and there are such seats. This works once "너는 마스터다" ("you are the master") has been typed. Before that the command says "not measured", and the app does not ask.
- The conversation a seat remembers: if the record differs from the real conversation, Javis watches for about a minute and then puts it right. It leaves the record alone if another seat has that conversation or if it cannot be confirmed. This, too, works once "너는 마스터다" has been typed.
- Going on where you were: when a Claude seat is opened again after Javis or its window went down, the saved conversation goes on. Add `--fresh` to `cys launch-agent` to start empty. A seat you closed on purpose starts empty, as before.
- The check before the memory of a seat is cleared: Javis first looks whether the seat has saved to its own file. If the saved text was cut short, the memory is not cleared and the seat is told. This is checked only when a head or a CSO clears a seat with `cys cycle-agent`. A `/clear` typed in the window itself is not checked.
- Options you gave a seat yourself: `--settings`, `--setting-sources`, `--add-dir`, `--mcp-config` and `--plugin-dir` of a Claude seat you opened by hand are added again when it comes back.
- Login files: 0.15.5 had an option for Windows that copied the login file to every department. It was off by default, and it is gone now.
- One seat for each role: bringing seats back opens one seat for each role. Two restores at once do not start the same seat twice.
- The notice after seats are brought back: the end of the command alone is no longer called a return. Departments that failed and departments whose result could not be checked are counted separately.
- Codex seats: a Codex seat has its own tab, and the commands it starts reach its own department.
- Codex seats on a Mac: what Codex answers by itself at its start is no longer taken for unsent text, which kept messages waiting.
- Opening the same role twice: `cys launch-agent` does not close the seat that is there and types nothing into it while its worker runs.
- Starting a seat again: when a head starts a seat of its own department again after its program has ended, the seat comes back with the text of its role. Before, it came without. On Windows this works only in a window that Javis opened with the login folder of that seat.
- The last words of a program: on Windows, the last text of a program that ends is brought to the screen before it closes.
- Narrow windows: a line never gets shorter than 80 columns. To see the hidden part, scroll sideways or turn the wheel while you hold Shift.

### Departments

- Restart one department: each department's row in the task list has a new button, 「다시 시작」 (restart). Only that department saves its work and starts again, and the others keep working. A department that is off shows the button 「켜기」 (start).
- The mark after an update: a click on it in the status bar opens the list of departments and restarts nothing. The head office is restarted with the button [↻ 재시작] at the top, which restarts all departments as well.
- Departments on a Mac: each one gets a macOS service. If a department goes down, the head office starts it again, a limited number of times. If it stops again after three restarts within 30 minutes, it stays off and you get one notice. Start it in the app then. A department you deleted is not started again.
- A department that is down: the list of the seats it should have stays. A department that cannot be read does not vanish from the approval view, and its last confirmed number stays. A running department that is missing from the list is put back by itself. A department you deleted is not put back. In the task list a department that cannot be read shows 0 nodes. On a Mac the number in the approval view does not stay when the department is stopped in the normal way.
- Empty windows in a department: a seat whose program has ended and whose window has stood empty for 10 minutes now counts as missing. Javis starts that seat again in a new window, at most three times in 6 hours. This goes for the master, the CSO, the worker and the Gemini and Codex reviewers. A further worker such as worker-2 is not started again while another worker is alive.
- Requests of a deleted department: if you answer one, no answer is sent and you are told that the department was deleted.
- Undoing a repair: "직전 수리 되돌리기" in the command palette first shows the latest repair of the selected department and undoes only the one you confirmed. If a file has changed in the meantime, nothing is changed.
- Stopping a department: on a Mac and on Linux the department tool waits up to 45 seconds before it stops the department by force. In 0.15.5 it was 1.8 seconds.
- Department notices: waiting notices are delivered when the head's session starts, on Windows too. This goes for a Claude head only, and only for notices in the department's own folder. Notices that some tools write into another folder are not delivered.
- The supervisor seat: it does not open by itself. To have one, type `cys launch-agent --role overseer --agent claude` in an empty terminal window of the department that is to have it, one in which no AI runs. It starts on Haiku 5.5 even if the department's setting names another model. If it has something to read and does not answer, it is woken again after 30 minutes and then every 6 hours.
- The task board in the Office tab: it shows the tasks the seats really write. Before, it looked in another folder. It shows the tasks of the head office only, not those of the departments.

### Messages

- Long titles: messages now reach a Claude seat whose title fills the top line of its input box. This also holds when the title has an emoji, an arrow or Thai letters in it, and commands such as `/exit` go in too, in their turn.
- The usage-limit window: while Claude shows its limit window or a payment window, Javis by itself puts no text and no Enter into it. Javis knows these windows by their words, so it can miss one if Claude words it differently. One of the choices can cost money, so please choose yourself.
- Approval words: the words "Do you want to proceed" left on the screen of an idle Claude seat no longer hold its messages while Claude shows its idle title. If a line such as "1. Yes" is visible, they still wait. The notice that a seat waits for an approval no longer copies the words on the screen, so the seat that gets the notice is not taken for a waiting one.
- Texts that begin with an exclamation mark: if a seat sends another seat a text that begins with `!`, it is not delivered and the sender is told. The window that got such a text ran it as a command. What you type yourself is untouched.
- Waiting messages that cannot be read: if the stored messages cannot be checked at the start, they are not sent and are kept aside. `cys status` says that this happened.
- Messages for a seat that has ended: the messages that waited for it are no longer deleted; the next seat of the same role gets them. If the seat is not open yet after an update or a restart, the messages wait until it opens and are delivered in order. After 10 minutes without the seat the head is told once. If you close a seat yourself, its messages are not handed on; they are saved in the file of the next line.
- Waiting messages that are cleared: when messages that wait for a seat are removed without being delivered, their full text is saved to a file first. The file of the head office is `~/.cys/state/dropped-delivery-base.jsonl`; the files of the departments are in the same folder, and their names begin with `dropped-delivery-`. On a Mac and on Linux other users of the computer cannot read them. Javis does not give these messages back by itself, and it does not limit the size of the files. You may delete these files if you do not need them.
- A stuck input box: if a seat waits because Javis believes that unsent text stands there, "Reset pending-input record" in the command palette frees it.
- Messages left in the input box: on a Mac and on Linux, if a text that Javis sent still stands in the input box and nothing was typed after it, Enter is sent once more.
- Messages held back by a question window: on a Mac and on Linux, if a question window holds back the Enter of a message from another seat, Enter is sent once after the window closes. If the input box has changed or the window stays open for more than 10 minutes, it is not sent and the seat that sent the message is told.
- Scheduled jobs: a job that runs a command skips its turn while its last run is still going. A job that comes with Javis starts anew when its last run has been going for almost 10 minutes.

### Safety

- Permission to change a rule text: since 0.15.0, text that a seat sent could be counted as your permission by mistake. Now only what you type yourself in a window of the app and send with Enter counts as permission. This does not stop a program that runs under your account from changing the rule files itself.
- Scripts that send something out: they are not checked in this version. This text first said that shell scripts are read, stopped and asked about. That was not right.
- Commands that delete: a command that would delete a shared cache of the home folder (such as `~/.cache` or `~/.npm`) is refused, also when a seat types it itself. On a Mac the same goes for a Rust build folder that a running program uses. Javis sees only a typed `rm -r`, the cache-clearing commands of uv and npm with `--force`, and `cargo clean`, in Claude seats with a role. `find -delete`, Python and a command inside a script are not seen. On Windows a command that deletes a single folder inside such a cache (for example `~/.cache/uv`), or a cache folder written with `/c/`, can be missed.
- Connected tools: sending, changing or sharing through tools such as mail, calendar or documents needs a yes. One yes counts for that one tool, for 30 minutes. Reviewer, CSO and planner seats cannot send even with a yes and use only a fixed list of reading tools. The head can open further reading tools one by one with `cys connector allow`. This check, and the one on deletions in the line above, exist in Claude seats with a role only: not in a window before "너는 마스터다" is typed, and not in Codex and Gemini seats. Seats in a login folder added later get them only with the next version. On Windows they were not measured.
- Slack and Discord link: `cys channel stop` (stops the link), `cys channel lockdown` (locks everything) and `cys channel allow-remote-approve --off` (switches remote approval off) say done only when it was really saved. If it was not saved, they show an error.
- The fence around reviewers: a reviewer seat cannot type commands into other seats, open windows or answer in your place. On a Mac, Codex and Gemini reviewer seats run inside a fence of the operating system: they write only in named places and reach only the servers of their own model. If the fence cannot be set up, the seat does not start and says why.
- The "Allow" button: only the Javis app can now answer as you. Another program that pretends to be the app is refused, and this is written down. If your signed app is refused, make an empty file named `any-app` at the place named in the refusal and restart the daemon.
- Approvals: only an approval that Javis itself recorded as signed counts. An approval written in by hand without a signature is refused.
- What was stopped: `cys refusals list` shows what the checks stopped and how often.
- The number of your order: when the head office hands an order down to a department, it must name which of your orders it comes from, or why it has none. This is asked only when the text begins with "[CEO 지시" or "[CEO handdown".
- Reports of done: if the record of an order says something is left and the report does not say so, the head cannot close the order as done. Naming it in the report, or giving a reason, lets the head close it. This is asked only when the order is closed as done, not when it is closed as answered or deferred, or called done in the chat.

### Update and Install

- Update on a Mac: the new app is unpacked beside the old one and checked before the change, and the old one is kept until the new one has started and passed its check. This way is used from the update after 0.15.6 on.
- Repairs you approved: an update joins a repair in use to the new file or leaves it. If it cannot be joined, the new file is used and your repaired copy is kept beside it. `cys repair list` shows which file it is and the command to put it back.
- Install on Windows: the installer adds the cys folder at the end of your account's PATH, so a new terminal knows the command `cys`. So far this was checked only by reading the code and with automatic tests, not on a real Windows PC. To undo it, type `cys path-repair undo` before you uninstall the app. Uninstalling the app also deletes the scheduled task `cysd`.
- The daemon on Windows: one cause of its sudden end is repaired. This is not yet checked on a real Windows PC.
- The window that installs Claude: after you install Claude in the window [CLI 설치], the line that starts Claude is typed once into a free terminal. The line starts Claude in the mode that asks for no permission, and the window says so first. If you do not want this, untick Claude. From 0.15.6 on this happens on Windows too. If no terminal is idle within about 18 seconds after the installation, nothing is typed.
- A daemon that is off: ordinary `cys` commands no longer start it by themselves. They say in one line what to do and end with exit code 69. Open the app or type `cys daemon start`. `CYS_NO_AUTOSTART` has no effect any more.

## Known Faults

These faults are still in this release. The whole list stands in "Faults and Limits That Remain in 0.15.6" (docs/KNOWN-FAULTS-0.15.6.md).
- A Codex worker and Esc: this fault is new in 0.15.6. If you press Enter in the window of a Codex worker and then Esc right away, messages to that worker can wait. Press Enter once more in that window. If the messages still wait, open the command palette (⌘K on a Mac) and choose the line of that worker under "Reset pending-input record".
- The list of orders: an order you typed can be missing from the list. For an important order, ask the head whether it is on the list, and give it again if it is not.
- Upper and lower case in folder names: if the disk tells upper and lower case apart and two folders differ only in case, the guard that limits writing takes them for the same folder. Do not make folders with such names.
- The rules of a Codex seat: a start now counts as verified only when Codex's own record holds the rules. On Windows, and on Linux where that record cannot be seen, it says "not measured" and the start stays not verified. This does not mean that the start failed. Ask such a seat first which rules it got, and open it again if it got none. This was checked with a stand-in program; it was not tried with a real Codex on this version.

## Measurements

The results of the automatic tests stand in the run records of this version on GitHub (Actions). Some of the Windows tests do not stop a release when they fail; a failure stands in those records. With `SHA256SUMS.txt`, published with the release, you can check that a downloaded file is the original.

## Going Back

If something goes wrong, go back to 0.15.5 on a Mac like this. The full guide, in Korean, is docs/GOING-BACK-0.15.6.md.
1. Open the Mac's Terminal app and paste `/Applications/cys.app/Contents/MacOS/cys rules off --machine`. Then the head office and the departments all go back to the old texts. Only the head office or a department for which you switched the rules on by itself stays as it is, and its name is shown. If it is the head office, paste the same command once more without `--machine`. If it is a department, type only "규칙 끄기" (rules off) yourself in the window of that department's master. The master has to run the command for it, so type `cys rules status` afterwards in an empty terminal window of that department. The first line must begin with "Living rules off" and show the id of that department (such as "부서 dept-1"). On Windows and Linux type `cys rules off --machine` in a PowerShell or terminal window outside Javis. In a window inside Javis the command is refused. Without this step the head office's seats still get the rule texts of 0.15.6 under 0.15.5.
2. Quit the app, rename it, put the 0.15.5 app into the Applications folder and open it. If the status bar shows "세션 보존 중", click it and press "교대". Some seats may not open again, and some may open with a new conversation instead of the old one. The conversation files stay. If a seat has not come back, ask the master of that department to start it again.
3. Type `cys init-pack --force` in a new window, and once more in each department's tab. Without this step, connected tools such as mail and calendar stay blocked. The seats of a department you made in 0.15.6 start only after this step.
4. Commands you allow while you are on 0.15.5 must be allowed once more after the next update to 0.15.6. The new rule texts you switched off do not come back by themselves either; type `cys rules on --machine` if you want them. The head office or a department that you switched off by itself stays off; type `cys rules on` there.
5. A department that is in your list but was off can start by itself.

These steps were tried on a Mac, by commands, in a private test home with test programs in place of the real Claude. The download, the app itself with its windows and buttons, and Windows were not tried. The versions tried were 0.15.5 as published and a build that on a Mac does the same as 0.15.6.
