# 0.15.6 에 남아 있는 결함과 한계

이 글은 태그 v0.15.6 을 붙인 뒤에 바로잡은 글입니다. 그 태그와 소스 압축 파일에 있는 같은 이름의 글에는 사실과 다른 문장이 있습니다. main 에 있는 이 글이 맞습니다: https://github.com/idoforgod/cys-terminal/blob/main/docs/KNOWN-FAULTS-0.15.6.md

알고 있지만 이 판에서 고치지 못한 것을 모았습니다. 앞의 두 묶음에는 항목마다 언제 생기는지, 무슨 일이 생기는지, 무엇을 하시면 되는지를 적었습니다.

## 마주치실 수 있는 것

- 맥의 Gemini 리뷰어 좌석과, Windows 에서 부서를 만들어 쓰실 때의 모든 Gemini 좌석은 닫혔다가 다시 열릴 때마다 새 대화로 시작하므로 그 좌석에서 나누던 대화는 이어지지 않고, 저장된 검토 결과와 다른 파일은 그대로 남습니다. 검토 도중에 닫혔다면 그 검토를 다시 맡겨 주세요.
- **창이 글자 60칸보다 좁으면, 자비스가 그 창의 화면을 잘못 읽어 메시지가 기다릴 수 있습니다.** 0.15.7, 0.15.8, 0.15.10, 0.15.11 에 있는 한계이고, 0.15.6 에는 없습니다. 0.15.6 은 좁은 창의 글을 오른쪽에서 잘라 보였고, 0.15.7 은 글을 창 너비에 맞추기 때문입니다. 언제: 자비스는 마스터의 창을 왼쪽 3분의 1에 놓습니다. 그래서 앱에서 창들이 놓이는 자리가 모두 합해 글자 180칸쯤보다 좁으면, 마스터의 창이 60칸보다 좁아집니다. 창의 경계를 끌어 좁히셨을 때도 그렇습니다. 그때 자비스가 답을 기다리는 질문이나 아직 보내지 않은 글을 잘못 알아볼 수 있고, 그 창으로 가는 메시지가 기다릴 수 있습니다. 하실 일: 앱의 창을 넓히시거나, ⌘ 와 - 를 함께 몇 번 눌러 글자를 작게 하세요. Windows 에서는 Ctrl 과 - 입니다.
- **마스터의 창이 왼쪽이 아닌 곳에 서거나 아주 좁을 수 있습니다.** 0.15.6 과 같습니다. 언제: 다른 창들이 이미 있는 워크스페이스에서 직접 여신 창에 새 마스터를 켜셨을 때, 또는 0.15.6 이 저장한 워크스페이스에 마스터 곁에 직접 여신 창이 있을 때입니다. 없어지는 것은 없습니다. 하실 일: 위쪽의 [정렬] 을 한 번 누르세요. 마스터의 창이 왼쪽에 서고 너비가 3분의 1이 됩니다. 끌어서 바꾸신 다른 창의 너비도 표준으로 돌아갑니다. 끌어서 창을 옮기거나 너비를 바꾸신 워크스페이스에 글자 60칸보다 좁은 창이 있으면, 0.15.7 을 처음 켤 때 한 번 저절로 표준 배치로 정렬됩니다. 그 뒤에 바꾸신 너비는 그대로 둡니다.
- **직접 치신 지시가 지시 목록에서 빠질 때가 있습니다.** 0.15.5 에도 있는 결함입니다. 빠졌다는 말은 화면에 나오지 않고, 하던 대화는 그대로 이어집니다. 나중에 부서장의 기억을 비웠거나, 다시 시작한 뒤 하던 대화가 돌아오지 않고 새 대화로 열렸을 때 드러납니다. 그때 그 지시는 남은 지시 가운데에 없으므로, 부서장이 따로 적어 두지 않았다면 아무도 이어서 하지 않습니다. 알려진 예를 들면, 하나는 [중요] 나 [리뷰] 처럼 대괄호로 시작하는 말인데, 자비스가 아직 한 번도 글을 보낸 적이 없는 창에 치신 경우입니다. 처음 쓰실 때 Claude 를 직접 켜신 창이 주로 그렇습니다. 직원은 그 말을 읽고 그대로 하지만, 목록에 없으니 나중에 아무도 다시 챙기지 않습니다. 대괄호 없이 쓰시면 목록에 올라갑니다. 다른 하나는 "[큐 다이제스트 2건 …" 처럼 시작하는 묶음 메시지 뒤에 이어 쓰신 말인데, 그 묶음이 남아 있는 배달 기록보다 오래된 경우입니다. 모든 경우를 아는 것은 아닙니다. Codex 직원의 창처럼 치신 말이 하나도 목록에 오르지 않는 창은 따로 알아보실 수 있습니다. 제목에 "[no order list]" 라고 나오고, cys status 가 까닭을 말합니다. 0.15.5 와 똑같이, 컴퓨터가 몹시 바쁠 때는 새 지시가 목록에 몇 분 늦게 나올 수 있습니다. 직원은 그 지시를 바로 받으니, 목록에 없으면 몇 분 뒤에 한 번 더 확인하세요. 지시를 적어 두는 장치가 없거나 제대로 움직이지 않는 창에서는, 지시가 목록에 아예 들어가지 못할 수도 있습니다. 자비스가 그 새 대화의 파일을 읽기 전에 그 창이 끝났을 때입니다. 그때도 직원은 지시를 받았습니다. 하실 일: 지시는 그런 글 뒤에 붙이지 말고 따로 보내 주세요. 중요한 지시는 부서장에게 지시 목록에 있는지 물어보고, 없으면 다시 말씀해 주세요.
- **업데이트 뒤에 고친 규칙이 직원에게 전해지지 않습니다.** 언제: 새 규칙 글이 켜져 있는 동안 규칙 파일을 직접 고치셨을 때입니다. 고친 내용은 파일에 남지만, 직원은 마지막으로 승인된 글을 받고 화면에는 아무 말도 나오지 않습니다. 하실 일: cys rules check 를 치면 고친 파일의 이름이 나옵니다. 쓰시려면 고친 파일의 이름을 붙여 마스터의 창에 "soul.md 승인" 처럼 직접 치세요. 그러면 다음에 시작하는 직원부터 그 글을 받습니다. 이 일은 Claude 마스터의 창에서만 되고, 마스터가 명령을 실행해야 이루어집니다.
- **0.15.6 에서 새로 만드신 부서에는 그 부서만의 규칙 파일이 없습니다.** 그 부서의 폴더에 soul.md 를 만들어 적으셔도 직원에게 전달되지 않고, 화면에는 아무 말도 나오지 않습니다. cys rules check 와 cys rules status 도 그 글이 전달되지 않는다고 말하지 않습니다. 하실 일: 한 부서에만 쓰실 규칙은 본부의 규칙 파일에 부서 이름을 넣어 적으세요. 예를 들면 "디자인 부서에서는 보고서를 한 쪽으로 쓴다" 처럼 적고, 본부의 마스터 창에 "soul.md 승인" 이라고 직접 치세요. 다음에 시작하는 직원부터 그 글을 받습니다.
- **Claude 로그인이 끝난 직원은 저절로 돌아오지 않습니다.** 0.15.5 와 같습니다. 같은 로그인을 쓰는 직원 여럿이 동시에 켜지면, 그 로그인이 끝날 수 있습니다. 하실 일: 그 직원의 창에서 /login 을 치고 다시 로그인하신 뒤, 하던 일을 계속하라고 말씀하세요.
- **사용 한도에 걸린 직원은 다른 계정으로 스스로 옮겨 가지 않습니다.** 하실 일: 한도가 풀리는 시각까지 기다리시거나, 급한 일은 다른 직원에게 맡기세요.
- **Windows 에서는 Codex 직원이 규칙 글을 받았는지 확인하지 못합니다.** Linux 에서도 Codex 의 기록이 보이지 않으면 그렇습니다. 시작할 때 "not measured"(재지 못함)라고 나오고, 직원은 켜지지만 확인되지 않은 시작으로 남습니다. 맥에서는 Codex 의 기록에 규칙이 없으면 시작이 실패했다고 알립니다. 하실 일: 일을 맡기기 전에 어떤 규칙을 받았는지 물어보고, 모른다고 하면 닫았다가 다시 여세요. 이것은 대역 프로그램으로 확인했고, 실제 Codex 로는 이 판에서 해 보지 못했습니다.
- **Codex 직원에게 글을 보내신 바로 뒤에 Esc 로 멈추시면, 그 직원에게 가는 메시지가 기다릴 수 있습니다.** 0.15.6 에서 새로 생긴 결함입니다. 언제: Codex 직원의 창에서 Enter 로 글을 보내시고, 곧바로 Esc 를 누르셨을 때입니다. 그 창에서 다음에 Enter 를 누르실 때까지 메시지가 들어가지 않습니다. 하실 일: 그 창에서 Enter 를 한 번 더 누르세요. 그래도 기다리면 명령 팔레트(맥은 ⌘K)에서 "Reset pending-input record" 가운데 그 직원의 줄을 고르세요.
- **긴 글이 Codex 직원의 입력칸에 남을 수 있습니다.** 언제: Codex 가 글 뒤의 Enter 를 받지 않았을 때입니다. Codex 는 긴 글을 "[Pasted Content 1234 chars]" 처럼 줄여 보여 주므로, 자비스가 보낸 글인지 알아보지 못해 Enter 를 다시 보내지 않습니다. 하실 일: 입력칸에 그런 표시가 남아 있으면 Enter 를 눌러 주세요.
- **허락을 기다리던 작업이 기다림을 잃을 수 있습니다.** 언제: 직원이 허락을 청해 놓고 기다리는 동안 데몬이 다시 시작될 때입니다. 하실 일: 허락하신 뒤에도 일이 이어지지 않으면 그 직원에게 다시 말씀해 주세요.
- **직원이 실행하는 셸 스크립트를 자비스가 검사하지 않습니다.** 작업 폴더를 통째로 옮기거나 지우는 스크립트도, 무엇을 밖으로 보내는 스크립트도 묻지 않고 실행됩니다. 어느 컴퓨터에서나 그렇고, 0.15.5 와 같습니다. 하실 일: 중요한 폴더는 따로 복사해 두세요.
- **밤 연구가 되지 않아도 자비스가 알리지 않습니다.** 밤 연구는 새벽 1시에서 7시 사이에 새 논문과 저장소를 찾아 아침에 보고하는 기능입니다. 0.15.5 에도 있는 결함입니다. 언제: Claude 가 사용 한도에 걸렸거나, 로그인이 끝났거나, 인터넷이 끊겼거나, 그 시간에 컴퓨터가 꺼져 있거나 잠들어 있을 때입니다. 같은 일이 사흘 밤 이어지면 밤 연구가 꺼지고, 누가 다시 켤 때까지 돌지 않습니다. 밤마다 컴퓨터를 끄거나 재우셔도 그렇습니다. 꺼질 때는 본부의 부서장에게만 한 줄이 갑니다. 하실 일: 아침 보고가 며칠 오지 않으면 본부의 부서장에게 "밤 연구가 꺼졌는지 보고, 꺼졌으면 javis_mgrloop.py unfreeze --by head 로 다시 켜 줘" 라고 말씀하세요. 그 시간에는 컴퓨터를 켜 두세요.
- **Windows 에서는 밤 연구가 돌지 않습니다.** 하실 일: 새 논문이 필요하시면 부서장에게 찾아 달라고 직접 말씀하세요.
- **"너는 마스터다" 라고 치면 시작 프로그램이 두 번 돕니다.** 하실 일은 없습니다.
- **Windows: PATH 안내대로 다시 해도 되지 않습니다.** 언제: cys 가 PATH(명령을 찾는 폴더 목록)에 폴더를 더한 뒤에, 다른 프로그램이 PATH 를 바꿨을 때입니다. 앱에서 Claude 같은 프로그램을 설치하면 "Your Windows PATH changed. Cys left it as it found it. Finish the other change before trying again." 이라는 영어 안내가 나올 수 있습니다. 다시 해도 같은 안내가 나옵니다. 원래 있던 PATH 는 그대로이고, cys 는 자주 쓰는 설치 폴더를 따로 찾아보므로 직원은 대개 그대로 켜집니다. 하실 일: 안내를 닫고 그대로 쓰셔도 됩니다. cys 밖의 새 터미널에서 그 프로그램의 명령을 찾지 못하면, Windows 의 환경 변수 설정에서 그 프로그램의 폴더를 PATH 에 직접 더해 주세요. 이때는 앱을 지워도 cys 폴더가 PATH 에 남을 수 있으니, 같은 곳에서 지우시면 됩니다.
- **Windows: 입력칸에 남은 글을 자비스가 다시 보내지 않습니다.** 하실 일: 직원의 입력칸에 자비스가 보낸 글이 남아 있으면 Enter 를 눌러 주세요.
- **Windows: 부서의 요청에 답하실 때, 그 답을 받는 쪽이 정말 그 부서인지 확인하지 않습니다.** 맥에서는 같은 사용자의 프로그램인지까지만 확인합니다. 0.15.5 보다 나빠진 것은 아닙니다. 하실 일: 뜻밖의 요청이 보이면, 답하시기 전에 그 부서장에게 정말 청했는지 물어보세요.
- **Windows 에서는 오피스 탭을 돌리는 작은 프로그램(python3.exe)이 자비스를 업데이트하거나 삭제해도 꺼지지 않고 남습니다.** 0.15.5 와 같습니다. 그래서 업데이트한 뒤에도 Windows 에서 로그아웃하실 때까지는 이전 판의 프로그램이 오피스 탭을 보여 주고, 업데이트 뒤에 맡기신 일이 그 탭의 작업 보드에 나오지 않을 수 있습니다. 삭제하신 때에는 이 프로그램과 설치 폴더의 파일 일부가 로그아웃하실 때까지 남습니다. 사용자의 파일이나 맡기신 일이 없어지지는 않습니다. 하실 일: 업데이트하거나 삭제하신 뒤 Windows 에서 로그아웃했다가 다시 들어오세요.
- **Windows 에서는 자비스가 창이나 그 안의 프로그램을 끝낼 때, 자비스와 상관없는 다른 프로그램들까지 함께 꺼질 수 있습니다.** 창을 닫거나 다시 켤 때, 자비스를 끄거나 업데이트하거나 삭제하실 때, 자비스가 남은 프로그램을 스스로 치울 때입니다. 그 프로그램들에 저장하지 않은 내용이 있었다면 잃을 수 있습니다. 가장 걱정한 경우를 GitHub 의 Windows 컴퓨터에서 한 번 만들어 보니, 상관없는 프로그램은 꺼지지 않았습니다. 사용자의 Windows PC 에서는 재어 보지 못했습니다. 0.15.5 에도 같은 부분이 있습니다. 하실 일: 다른 프로그램에서 하시는 일은 자주 저장해 주세요.
- **업데이트한 바로 뒤에 "부서 N곳을 켜지 못했습니다" 라고 나오지만, 부서는 켜질 수 있습니다.** 언제: 부서가 있는 컴퓨터에서, 앱이 같은 부서를 두 길로 동시에 켤 때입니다. 알림의 끝에 "dept_busy" 라고 나옵니다. 얼마나 자주 그런지는 재지 못했습니다. 하실 일: 1분쯤 기다렸다가 그 부서의 탭을 보세요. 직원이 나와 있으면 그대로 쓰시면 됩니다. 비어 있으면 [지금 켜기] 를 누르세요.
- **맥에서 부서의 요청에 허락하는 단추가 나오지 않을 때가 있습니다.** 언제: 컴퓨터가 바빠서 본부의 답이 늦을 때 잠깐 그렇고, 지운 부서의 기록을 읽을 수 없으면 계속 그렇습니다. 요청에는 "이 부서의 항목은 앱에서 처리할 수 없습니다" 라고 나옵니다. 하실 일: 잠시 뒤에 다시 보세요. 그래도 단추가 없으면 [그 부서로 이동] 을 누르고, 그 부서장의 창에서 직접 답하세요.
- **자비스를 처음 설치하신 컴퓨터에서는, 처음 켠 뒤 3분쯤까지 마스터가 직원에게 일을 넘기지 못합니다.** 0.15.5 와 같습니다. 그때 "수리 상태 파일을 읽을 수 없어 일반 작업 배정을 보류합니다" 라는 말이 나오지만, 고장 난 것은 없고 파일이나 일이 없어지지도 않습니다. 재어 보았더니 맥에서는 160초, Windows 에서는 91초 뒤에 저절로 풀렸습니다. 그 전에 자비스를 끄시면 다음에 켤 때 다시 기다리셔야 할 수 있습니다. 하실 일: 3분쯤 기다리신 뒤 같은 일을 다시 맡기세요.

## 드물게 생기는 것

- **디스크가 느리면, 재시작이 실패했다고 나와도 조금 뒤에 켜질 수 있습니다.** 0.15.5 에도 있는 결함입니다. 언제: 업데이트한 바로 뒤처럼 새 파일을 많이 쓸 때, [↻ 재시작] 을 누르셨을 때입니다. 앱을 처음 켤 때는 위쪽 줄에 "데몬 대기 중" 이라고 나오고, 기다리시면 스스로 이어집니다. 하실 일: 몇 초 기다렸다가, 위쪽 줄에 새 버전이 보이면 [↻ 재시작] 을 한 번 더 누르세요.
- **Windows 에서 Claude 를 npm 으로만 설치하셨으면, 설치가 끝난 뒤 첫 창에서 Claude 가 저절로 켜지지 않습니다.** 0.15.5 에도 있는 한계입니다. 하실 일: 그 창에 claude 라고 입력해 직접 켜세요. 저절로 켜지게 하시려면 Anthropic 의 공식 설치 프로그램으로 Claude 를 한 번 설치하세요.
- **대소문자만 다른 폴더를 같은 폴더로 봅니다.** 언제: 디스크가 대문자와 소문자를 구별하고, 대소문자만 다른 같은 이름의 폴더가 둘 있을 때만입니다. 그때는 정해진 곳에만 써야 하는 직원이 다른 폴더에도 쓸 수 있습니다. 0.15.5 에도 있고, Linux 에서는 확인하지 못했습니다. 하실 일: 대소문자만 다른 폴더를 만들지 마세요.
- **본부의 직원 명단이 망가지면 본부의 직원이 스스로 다시 켜지지 않을 수 있습니다.** 언제: 부서가 하나라도 있는 컴퓨터에서, 명단 파일이 망가졌고 그 예비 파일도 쓸 수 없을 때입니다. 자비스는 명단의 사본을 따로 저장해 두지만, 이때 그 사본을 찾지 못합니다. 그러면 그 시작에서는 본부의 직원을 아무도 켜지 않습니다. 부서가 하나도 없으면 사본을 찾아 명단을 되살립니다. 부서가 하나뿐이고 마지막 사본에 본부의 명단이 빠져 있으면, 그 부서의 명단을 본부의 것으로 잘못 가져와 부서 직원의 이름이 본부의 명단에 섞입니다. 0.15.5 에도 있는 결함입니다. 하실 일: 본부의 부서장에게 쓰시던 직원을 다시 켜고, 섞인 이름이 있으면 명단에서 빼 달라고 말씀하세요.
- **새 앱이 켜지지 않아도 예전 앱이 스스로 돌아오지 않습니다.** 언제: 맥에서 새 앱이 검사는 통과했지만 켜지지 않을 때입니다. 하실 일: '0.15.6 에서 0.15.5 로 되돌리기'(docs/GOING-BACK-0.15.6.md) 안내의 3번부터 따라 하세요.
- **규칙 파일을 저장하는 순간이 겹치면 저장한 내용이 사라질 수 있습니다.** 언제: 자비스가 같은 파일을 쓰는 아주 짧은 순간에 저장하셨을 때입니다. 하실 일: 규칙 파일을 고친 뒤에는 한 번 다시 열어 확인하세요.
- **명령이 부서 대신 본부로 갈 수 있습니다.** 언제: 홈 폴더의 이름에 작은따옴표 세 개가 잇달아 있거나, Windows 에서 부른 프로그램을 알아내지 못할 때입니다. 0.15.5 보다 나빠진 것은 아닙니다. 하실 일: 부서에서 친 명령이 그 부서에서 되지 않았으면, 본부에서 되었는지 보세요.
- **멈춰 있던 직원의 창에 Enter 가 두 번 들어갈 수 있습니다.** 언제: 맥이나 Linux 에서, 자비스가 글을 보낼 때 그 직원의 프로그램이 완전히 멈춰 있다가 다시 움직일 때입니다. 두 번째 Enter 는 빈 입력칸에 들어가므로 대개 아무 일도 없습니다. /clear 같은 명령은 두 번 보내지 않습니다. 하실 일은 없습니다.
- **멈춘 예약 작업 옆에 같은 작업이 또 켜질 수 있습니다.** 언제: 자비스에 들어 있는 예약 작업이 끝나지 않고 멈춰 있을 때입니다. 1분마다 도는 작업도 10분에 한 번쯤만 하나 더 켜집니다. 자비스는 멈춘 작업을 끄지 않으므로, 그런 작업이 쌓이면 컴퓨터가 느려질 수 있습니다. 하실 일: 컴퓨터가 느려지면 컴퓨터를 다시 시작하세요. 멈춘 작업이 모두 끝납니다.
- **어떤 Claude 직원은 시작할 때 규칙과 안내 글을 두 번 받습니다.** 언제: 직원이 자기 부서의 것이 아닌 로그인 폴더에서 일하고, 그 폴더에 직접 넣으신 훅의 명령에 $ 나 * 나 \ 가 들어 있을 때입니다. Windows 에서는 언제나 그렇습니다. 빠지는 규칙은 없고, 시작할 때마다 사용량이 조금 더 듭니다. 0.15.5 에서는 그런 직원이 모두 그랬습니다. 하실 일은 없습니다.
- **로그인 폴더를 지우시면, 그 폴더를 쓰던 Claude 직원은 켜지지 않습니다.** 일부러 그렇게 합니다. 자비스가 다른 계정의 로그인으로 그 직원을 켜는 일을 막으려는 것입니다. 까닭은 그 직원을 켜는 명령의 답에 나옵니다. cys status 에는 처음 24시간 동안 이 직원이 나오지 않고, 그 뒤에도 까닭은 나오지 않습니다. 하실 일: 새 창에서 cys launch-agent --role ROLE --agent claude --config-dir FOLDER 를 치세요. ROLE 자리에는 그 직원의 역할 이름을, FOLDER 자리에는 쓰실 로그인 폴더를 넣으세요. 그 직원의 대화도 지운 폴더에 있었다면 새 대화로 시작합니다.
- **본부의 데몬을 다른 주소로 켜시면, 정해진 때에 하는 일 세 가지가 되지 않습니다.** 언제: CYS_SOCKET 에 다른 주소를 넣고 본부의 데몬을 켜셨을 때만입니다. 직원이 모두 멈춘 부서를 다시 켜는 일, 본부의 부서장에게 모든 부서를 맡기는 일이 미뤄졌을 때 그것을 마치는 일, 밤 연구입니다. 데몬이 멈춘 부서를 다시 켜는 새 기능도 되지 않습니다. 화면에는 아무 말도 나오지 않습니다. 0.15.5 에서는 그렇게 켜도 세 가지를 모두 했습니다. 하실 일: CYS_SOCKET 을 지우고 데몬을 다시 켜세요. 예전 주소의 창 목록은 따라오지 않으니, 부서장에게 쓰시던 직원을 다시 켜 달라고 말씀하세요.

## 작은 한계

- 직원이 보낸 메시지는, 아직 전해지지 않았어도 보낸 직원이 거두어들일 수 없습니다.
- 부서장은 새 소식이 아닌 알림에도 깨어날 때가 있습니다.
- 부서장의 대화가 시작될 때 전하는 알림은 한 번에 다섯 개까지이고, 전하는 도중에 끊기면 같은 알림이 한 번 더 갈 수 있습니다.
- 한 보고에 같은 파일의 확인값이 둘 적혀 있고 하나가 맞지 않으면, 감독 도구는 "판정 없음" 으로 남깁니다.
- Windows 에는 검토 직원을 가두는 운영체제의 울타리가 없습니다.
- Windows 에서는 감독 도구가 10분마다 하는 점검이 되지 않습니다. 자비스가 Windows 에서 안전하게 쓰는 법을 아직 갖추지 못해 쓰지 않는 파일이 있기 때문입니다. 같은 까닭으로 일을 단계로 나누는 명령(phase-plan)은 작업 지시를 내지 못하고, 작업 순서(task graph)의 계획 파일과 알려진 조용한 실패의 목록(silent-failure-catalog)도 새로 쓰이지 않습니다. 0.15.5 와 같습니다. 직원이 멈춘 것 같으면 그 창을 직접 보세요.
- 맥과 Linux 에서 cys new-surface --cmd claude 를 쳐서 Claude 를 바로 여신 창은, 자비스를 멈추거나 업데이트할 때 하던 일을 마칠 30초를 받지 못할 수 있습니다. 그 창의 마지막 대답이 중간에 끊길 수 있습니다.
- 승인에 서명하는 열쇠는 키체인이 아니라 파일에 있어서, 내 계정으로 도는 나쁜 프로그램이 마음먹으면 거짓 승인을 만들 수 있습니다. 0.15.5 보다는 어렵습니다.
- 새 규칙 글로 바뀐 것을 알리는 창은 없습니다.
- Claude 설치 창에서 「다시 시도」를 누르면 Claude 가 저절로 켜지지 않을 수 있습니다. 그때는 직접 켜세요.
- 업데이트하는 동안 ~/.cys/pack 폴더나 ~/.cys/pack-dept- 로 시작하는 폴더 안의 파일을 고쳐 저장하시면, 그 저장이 사라질 수 있습니다. 그런 파일은 업데이트가 끝난 뒤에 고치세요.
- 자비스가 심각한 고장만 스스로 고치는 것은 직원이 읽는 규칙입니다. 프로그램이 그 구분을 지키게 하지는 않으므로, 사소한 고장의 수리를 시작하는 직원이 있을 수 있습니다.
- 0.15.2 안내의 22번에 "일은 작업 그래프를 거쳐 배정됩니다", "반드시 돌아가는 기본값입니다" 라고 적은 것은 사실과 달라 바로잡습니다. 작업 그래프는 큰 일을 여러 직원에게 나눌 때 누가 무엇을 어떤 순서로 하는지 적어 두는 표입니다. 마스터는 일을 맡기기 전에 이 표를 먼저 만들라는 규칙을 받습니다. 하지만 프로그램은 마스터가 작업 지시를 만들면서 이 표를 붙였을 때만 검사합니다. 붙이지 않으면 검사하지 않고, 표가 없다는 말도 없이 지시를 내보냅니다. 그래서 두 직원이 같은 파일을 고치게 되어도 프로그램이 미리 알려 주지 못할 수 있습니다. 0.15.2 부터 0.15.6 까지 같고, 맥과 Windows, 처음 설치하신 컴퓨터에서도 같습니다. 하실 일: 없습니다.
- 비밀번호나 열쇠처럼 보이는 글을 가리는 기능은 모든 모양을 알아보지 못합니다. 비밀번호를 직원의 창에 치지 마세요.
- 감독 도구는 파일의 몇 줄만 들어 말한 보고가 맞는지는 판정하지 않습니다.
- 직원이 사용자를 불러 둔 기록(cys owner-need)은, 디스크 오류가 났거나 데몬이 바뀐 뒤에는 실제와 다를 수 있습니다. 부서장이 목록을 다시 읽고 맞춥니다.
- cys status --json 의 turn_running 값은 3초보다 짧게 끝난 일을 보여 주지 않습니다.
- 새 판에서 뺀 파일은 업데이트가 디스크에서 지우지 않습니다. 0.15.2 나 그 전 판을 쓰셨다면, 이제 쓰지 않는 ElevenLabs 와 HeyGen 스킬 폴더 6개가 ~/.cys/pack/skills 에 남아 있을 수 있습니다. 필요 없으면 지우셔도 됩니다.
- 예전 제품 파일을 일부러 되돌려 놓으셨다면, 업데이트가 그 파일을 새 파일로 바꿉니다.

## 이 판에 들어 있지 않은 것

0.15.6 에 넣지 못한 것입니다.
- 치신 지시를 보내시는 순간 빠짐없이 적어 두는 새 지시 목록.
- Codex 직원에게 글자를 대신 치지 않고 메시지를 바로 전하는 길과, 검토 요청이 검토 직원에게 닿았는지 확인하는 기능.
- 승인 탭을 없애는 일. 승인 탭과, 통제 화면의 누르는 단추는 그대로 있습니다.
- 심각한 고장을 고치는 데 사용자가 필요할 때 바로 알리는 기능, 모든 부서의 수리 시도를 하나로 세어 제때 멈추는 기능, 업데이트가 새 파일에 합치지 못해 옆으로 옮겨 둔 수리를 저절로 다시 넣는 기능.
- 자비스가 쓴 글과 두 번 잡힌 지시를 지시 목록에서 모두 걸러 내는 일.
- 창 크기를 바꿀 때 마스터 창의 글자가 깨지는 문제와, 일이 몰릴 때 화면이 늦는 문제를 고치는 일.
- 부서장이 부서 전체를 다시 시작하는 기능과, 업데이트 뒤에 새 부서가 기다리는 이유를 알리는 기능.
- 3D 사무실 앱과, 직원마다 쓰고 있는 도우미의 수를 보여 주는 표시.
- 조용히 기다리는 직원을 멈췄다고 잘못 알리는 문제를 고치는 일과, 거짓 완료 보고를 더 많이 찾아내는 일.
- 퇴근시킨 자리를 자동으로 다시 부르지 않게 하는 기능.
- 드물게 생기는 작은 표시와 기다림의 문제, 디스크가 부족할 때 예측 기능 하나가 멈추는 문제를 고치는 일.
- 일하는 직원이 시험을 먼저 쓰게 하는 장치, 끝내기 전에 시험을 다시 돌리는 장치, 일의 순서를 지키게 하는 장치.
- 밤 연구가 되지 않은 밤에 다시 시도하고, 아침 보고가 없는 까닭을 알려 드리는 기능.

## 확인하지 못한 것

- 실제 Windows PC 에서 설치, 업데이트, 컴퓨터 다시 시작을 해 보지 못했습니다. GitHub 의 Windows 컴퓨터에서 자동 시험만 돌렸습니다.
- 이번 판에서 고친 것 가운데 여섯 가지는 Windows 에서 재지 못했습니다: 대기 메시지 다시 읽기, 비어 버린 부서 자리 다시 켜기, 시작 점검의 규칙 파일 알림, 늦게 켜진 좌석과 대화를 두 번 비운 좌석에 규칙 전하기, CSO 의 파일 쓰기 제한.
- 이 글을 쓸 때까지, 부서가 있는 실제 맥에서 0.15.5 를 0.15.6 으로 올리는 것과, 다시 0.15.5 로 내리는 것을 끝까지 해 보지 못했습니다.
- 업데이트할 때 규칙 파일이 사라지지 않게 고쳤습니다. 자동 시험에서는 사라지지 않았지만, 이 글을 쓸 때까지 실제 맥에서 올리면서 확인하지는 못했습니다.

---

# Faults and Limits That Remain in 0.15.6

This text was corrected after the tag v0.15.6 was set. The file of the same name at that tag and in the source archives contains sentences that are not true. This one, on main, is right: https://github.com/idoforgod/cys-terminal/blob/main/docs/KNOWN-FAULTS-0.15.6.md

These are the faults and limits that we know of and did not repair in this release. In the first two parts each entry says when it happens, what happens and what you can do.

## What You May Meet

- A Gemini reviewer seat on a Mac, and every Gemini seat on Windows if you have departments, starts with a new conversation each time it was closed and opens again, so the talk in that seat does not go on, while its saved reviews and your other files stay. If it closed in the middle of a review, please ask for that review again.
- **In a pane with fewer than 60 columns Javis may read the screen wrongly, and a message can wait.** This limit is in 0.15.7, 0.15.8, 0.15.10 and 0.15.11, not in 0.15.6: 0.15.6 cut the text of a narrow pane off on the right, 0.15.7 fits it to the pane. When: Javis places the master's pane in the left third. So that pane has fewer than 60 columns when the whole area of the panes in the app is narrower than about 180 columns. The same holds for a pane that you drag narrower. Javis may then misread a question that waits for an answer, or a text that is typed but not sent, and messages to that pane can wait. What to do: make the window of the app wider, or make the letters smaller by pressing ⌘ and - together a few times. On Windows it is Ctrl and -.
- **The master's pane can stand somewhere else than on the left, or be very narrow.** This is as in 0.15.6. When: you start a new master in a pane that you opened yourself, in a workspace where other panes stand already, or a workspace saved by 0.15.6 has panes that you opened yourself beside the master. Nothing is lost. What to do: press [정렬] (arrange) at the top once. The master's pane then stands on the left with one third of the width. Other widths that you dragged go back to the standard too. If a workspace in which you moved panes or dragged widths has a pane narrower than 60 columns, 0.15.7 puts it into the standard arrangement once, by itself, when it starts for the first time. Widths that you drag after that stay as they are.
- **An order you typed can be missing from the list of orders.** 0.15.5 has this fault too. Nothing on the screen says that this one order is missing, and the open conversation goes on as usual. It shows later, when the head begins a new conversation: after its memory was cleared, or after a restart that did not bring the old conversation back. The order is then not among the open ones, and unless the head noted it elsewhere, nobody takes it up. Known examples. One: words that begin with something in square brackets, such as [important] or [review], typed in a window to which Javis has never sent anything. That is mostly a window in which a new user starts Claude by hand. The seat reads it and does it, but nobody reminds of it later. Without the brackets it comes on the list. Another: words behind a bundle of messages that begins like "[큐 다이제스트 2건 …", when the bundle is older than the delivery record that is left. Not all cases are known. A window whose typing never reaches the list, such as that of a Codex worker, can be recognised: its title shows "[no order list]", and cys status gives the reason. As in 0.15.5, on a very busy computer a new order can appear on the list some minutes late. The seat itself has it at once, so if it is not there, look once more after a few minutes. In a window where the part that writes orders down is missing or does not work, an order may not get onto the list at all: when that window ends before Javis has read its new conversation file. The seat got the order then too. What to do: send an order on its own, not behind such a text. For an important order, ask the head whether it is on the list, and give it again if it is not.
- **A rule you change after the update does not reach the workers.** When: you change a rule file yourself while the new rule texts are on. Your change stays in the file, but the workers get the text that was approved last, and nothing on the screen says so. What to do: type cys rules check; it names the files that were changed. To put it to use, type "approve" and the name of the file in the master's window, such as "approve soul.md". Workers that start after that get the text. This works in the window of a Claude master only, and the master has to run the command for it.
- **A department that you make in 0.15.6 has no rule files of its own.** If you make a soul.md in its folder and write in it, no worker gets it, and nothing on the screen says so. cys rules check and cys rules status do not say either that it is not delivered. What to do: write a rule for one department into the rule file of the head office, with the name of the department in it, for example "In the design department a report is one page long", and type "approve soul.md" yourself in the master's window of the head office. Workers that start after that get it.
- **A Claude worker whose login has ended does not come back by itself.** This is as in 0.15.5. If several workers that use the same login start at the same time, that login can end. What to do: type /login in the window of that worker, sign in again, and tell it to go on with its work.
- **A worker that reached its usage limit does not move to another account by itself.** What to do: wait until the limit ends, or give urgent work to another worker.
- **On Windows it cannot be checked whether a Codex worker got its rules.** The same holds on Linux when Codex's own record cannot be seen. The start says "not measured"; the worker runs, and its start stays marked as not verified. On a Mac the start is reported as failed when the rules are not in Codex's record. What to do: before you give it work, ask which rules it got; if it does not know, close it and open it again. This was checked with a stand-in program; it was not tried with a real Codex on this version.
- **If you stop a Codex worker with Esc right after you sent it a text, messages to that worker can wait.** This fault is new in 0.15.6. When: you press Enter in the window of a Codex worker and then Esc. No message goes in until you press Enter in that window the next time. What to do: press Enter once more in that window. If the messages still wait, open the command palette (⌘K on a Mac) and choose the line of that worker under "Reset pending-input record".
- **A long text can stay in the input box of a Codex worker.** When: Codex did not take the Enter behind the text. Codex shows a long text only in a form like "[Pasted Content 1234 chars]", so Javis cannot tell that it is its own and does not send the Enter again. What to do: if such a mark is left in the input box, press Enter.
- **Work that waits for your permission can lose its wait.** When: the daemon restarts while a worker waits for a permission it asked for. What to do: if the work does not go on after your yes, tell that worker once more.
- **Javis does not check the shell scripts that a worker runs.** A script that moves or deletes a whole work folder of yours, or sends something out, runs without a question. This is so on every computer, as in 0.15.5. What to do: keep a copy of important folders.
- **When the nightly research fails, Javis does not tell you.** The nightly research looks for new papers and code between 1 and 7 at night and reports in the morning. 0.15.5 has this fault too. When: Claude is at its usage limit, the login has ended, there is no internet, or the computer is off or asleep at that time. If the same thing happens three nights in a row, the research is switched off and stays off until someone switches it on again. This also happens if you switch the computer off or let it sleep every night. When it is switched off, only the head in the head office gets one line. What to do: if no morning report comes for some days, tell the head in the head office: "See whether the nightly research is switched off, and if so, switch it on again with javis_mgrloop.py unfreeze --by head." Leave the computer on and awake during those hours.
- **On Windows the nightly research does not run.** What to do: if you want new papers, ask a head to look for them.
- **If you type "너는 마스터다", the start program runs twice.** You need not do anything.
- **Windows: trying again as the PATH message says does not help.** When: another program changed PATH (the list of folders in which commands are found) after cys had added its folder. If you install a program such as Claude from the app, this message can appear: "Your Windows PATH changed. Cys left it as it found it. Finish the other change before trying again." Trying again gives the same message. Your PATH stays as it was, and cys looks into the usual install folders by itself, so the workers mostly start all the same. What to do: you can close the message and go on. If a new terminal outside cys does not find the program's command, add its folder to PATH yourself in the environment settings of Windows. In this case the cys folder can stay in PATH after you remove the app; you can delete it in the same place.
- **Windows: Javis does not send a text again that stayed in the input box.** What to do: if a text sent by Javis is left in a worker's input box, press Enter.
- **Windows: when you answer a request of a department, Javis does not check that the one who gets the answer really is that department.** On a Mac it only checks that the other side runs under your own user. This is not worse than in 0.15.5. What to do: if a request surprises you, ask the head of that department whether it made it before you answer.
- **On Windows the small program behind the office tab (python3.exe) does not end when you update or remove Javis.** This is as in 0.15.5. So after an update the program of the earlier version still shows the office tab until you sign out of Windows, and work you give after the update may be missing on the task board of that tab. After a removal this program and some files of the program folder stay until you sign out. No file of yours and no work is lost. What to do: after an update or a removal, sign out of Windows and sign in again.
- **On Windows, when Javis ends a window or a program in it, other programs that have nothing to do with Javis may end as well.** This concerns closing or restarting a window, stopping, updating or removing Javis, and leftovers that Javis clears away by itself. Work not saved in those programs could then be lost. We made the case we feared most once, on a Windows machine at GitHub, and the program that had nothing to do with Javis kept running. It was not measured on a user's Windows PC. 0.15.5 has the same parts. What to do: save your work in other programs often.
- **Right after the update the app can say that departments could not be started ("부서 N곳을 켜지 못했습니다"), although they start.** When: on a computer with departments, when the app starts the same department in two ways at once. The notice ends with "dept_busy". How often this happens was not measured. What to do: wait about a minute and look at the tab of that department. If the workers are there, just go on. If it is empty, press [지금 켜기].
- **On a Mac the buttons that answer a department's request are sometimes missing.** When: for a moment while the computer is busy and the head office answers late, and for good when the record of removed departments cannot be read. The request then says "이 부서의 항목은 앱에서 처리할 수 없습니다". What to do: look again after a moment. If the buttons are still missing, press [그 부서로 이동] and answer in the window of that department's head.
- **On a computer where Javis is new, the master cannot give work to a worker for about the first 3 minutes after the first start.** This is as in 0.15.5. Javis then says that the file with the state of the repairs cannot be read and that work is held, but nothing is broken, and no file and no work is lost. We measured that it ends by itself after 160 seconds on a Mac and after 91 seconds on Windows. If you close Javis before that, you may have to wait again at the next start. What to do: wait about 3 minutes, then give the same work again.

## What Happens Rarely

- **On a slow disk the restart can say that it failed, although Javis comes up a little later.** 0.15.5 has this fault too. When: you press [↻ 재시작] while many new files are written, such as right after an update. When you start the app, the top line says "데몬 대기 중"; just wait, it goes on by itself. What to do: wait a few seconds; when the top line shows the new version, press [↻ 재시작] once more.
- **On Windows, if Claude was installed by npm only, it does not start by itself in the first window after the installation.** 0.15.5 has this limit too. What to do: type claude in that window and start it yourself. If you want it to start by itself, install Claude once with Anthropic's own installer.
- **Folders whose names differ only in upper and lower case are taken for the same folder.** When: only if the disk tells upper and lower case apart and there are two such folders. Then a worker that may write in one place only can write in the other folder too. 0.15.5 has this too, and on Linux we did not check it. What to do: do not make folders whose names differ only in case.
- **If the list of workers of the head office is damaged, its workers may not come back by themselves.** When: the computer has at least one department, the file with the list is damaged, and its spare file cannot be used either. Javis keeps copies of the list elsewhere, but it does not find them then. Then it starts no worker of the head office at that start. Without any department it finds the copy and gets the list back. If there is only one department and the last copy lacks the list of the head office, it takes the list of that department instead, and the names of its workers get into the list of the head office. 0.15.5 has this fault too. What to do: ask the head in the head office to start the workers you had again and to take any wrong names out of the list.
- **If the new app does not start, the old app does not come back by itself.** When: on a Mac, the new app passed its check but does not start. What to do: follow the guide '0.15.6 에서 0.15.5 로 되돌리기' (docs/GOING-BACK-0.15.6.md, in Korean) from step 3 on; the release notes have the steps in English under "Going Back".
- **What you save in a rule file can be lost if two saves meet.** When: you save in the very short moment in which Javis writes the same file. What to do: after you change a rule file, open it once more and look.
- **A command can go to the head office instead of the department.** When: the name of your home folder holds three single quotes in a row, or on Windows the calling program cannot be found out. This is not worse than in 0.15.5. What to do: if a command that you typed in a department was not done there, look whether it was done in the head office.
- **A worker that stood still can get Enter twice.** When: on a Mac or on Linux, the program of that worker stands completely still while Javis sends it a text, and then goes on. The second Enter meets an empty input box, so mostly nothing happens. A command such as /clear is never sent twice. You need not do anything.
- **Beside a scheduled job that hangs, the same job can start again.** When: a scheduled job that comes with Javis hangs and does not end. Even a job that runs every minute starts one more only about every 10 minutes. Javis does not end the job that hangs, so such jobs can pile up and slow the computer down. What to do: if the computer gets slow, restart the computer. That ends all jobs that hang.
- **Some Claude workers get their start text twice.** When: a worker uses another login folder than its department's own, and a hook you put there yourself holds a $, a * or a \ in its command. On Windows it is always so. No rule is missing; each start costs a little more of your usage. In 0.15.5 it was so for every such worker. You need not do anything.
- **If you delete a login folder, the Claude worker that used it does not start.** This is on purpose: Javis must not start that worker on the login of another account. The reason is in the answer of the command that starts the worker. For the first 24 hours cys status does not show this worker, and after that it does not give the reason. What to do: in a new window type cys launch-agent --role ROLE --agent claude --config-dir FOLDER. Put the role of that worker in place of ROLE and the login folder you want to use in place of FOLDER. If its conversation was in the deleted folder too, it starts with a new one.
- **If you start the daemon of the head office at another address, three timed tasks are not done.** When: only if you put another address into CYS_SOCKET and start the daemon of the head office with it. They are: starting a department again whose workers have all stopped, putting the head of the head office in charge of all departments when that was postponed, and the nightly research. The new function that starts a department again when its daemon has stopped does not work there either. The screen says nothing about it. In 0.15.5 all three were done at such an address too. What to do: remove CYS_SOCKET and start the daemon again. The list of windows of the old address does not come along, so ask the head to start the workers you had again.

## Small Limits

- A worker cannot take back a message it sent, even if it was not delivered yet.
- A head sometimes wakes up for a notice that is no news.
- When a head's session starts, at most five notices are delivered at a time; if the delivery is cut off, the same notice can come once more.
- If a report names two check values for the same file and one of them does not fit, the overseer's tool says "no verdict".
- Windows has no fence of the operating system around the reviewer workers.
- On Windows the check that the supervisor tool makes every 10 minutes does not work. Javis has no safe way yet to write certain files on Windows, so it does not write them. For the same reason the command that splits work into steps (phase-plan) gives no tickets, and the plan file of a task graph and the list of known silent failures (silent-failure-catalog) are not written anew. This is as in 0.15.5. If a worker seems to stand still, look at its window yourself.
- On a Mac and on Linux, a window in which you opened Claude directly with cys new-surface --cmd claude may not get the 30 seconds to finish at a stop or an update. Its last answer can be cut off.
- The key that signs your approvals is in a file, not in a keychain, so a bad program that runs under your account could make a false approval if it is built to do so. It is harder than in 0.15.5.
- No window tells you that the rule texts were changed.
- If you press "다시 시도" (try again) in the setup window, Claude may not start by itself. Start it yourself then.
- If you change and save a file in ~/.cys/pack, or in a folder that begins with ~/.cys/pack-dept-, while an update runs, that save can be lost. Change such files after the update has ended.
- That Javis repairs only serious faults by itself is a rule the workers read. The program does not enforce that difference, so a worker may begin to repair a small fault.
- The notes of 0.15.2 said in item 22 that work is given out through the work graph and that this is a default that always runs. That was not right, and we correct it here. The work graph is a list that says who does what, and in which order, when a big job is shared among several workers. The master has a rule to make this list before giving out work. But the program checks the list only when the master attaches it while making the work order. Without it nothing is checked, and the order goes out without a word that the list is missing. So when two workers are about to change the same file, the program may not warn beforehand. This is the same from 0.15.2 to 0.15.6, on a Mac, on Windows and on a new computer. What to do: nothing.
- Hiding text that looks like a password or a key does not recognise every form. Do not type a password into the window of a worker.
- The supervisor tool gives no verdict on a report that speaks of only some lines of a file.
- The list of calls for you (cys owner-need) can differ from the truth after a disk error or after the daemon was replaced. The head of the department reads the list again and puts it right.
- The value turn_running of cys status --json does not show work that ended in less than 3 seconds.
- An update does not delete files that a new version no longer has. If you used 0.15.2 or an older version, six folders of ElevenLabs and HeyGen skills that are no longer used can still be in ~/.cys/pack/skills. You can delete them if you do not need them.
- If you put an older product file back on purpose, an update replaces it with the new one.

## Not in This Release

These are not in 0.15.6.
- A new list of orders that writes down each order at the moment you send it.
- A way to give messages to a Codex worker without typing them, and a check that a review request reached the reviewer.
- The removal of the approval tab. The tab and the buttons in the control screen are still there.
- A notice when the repair of a serious fault needs you, one count of the repair attempts of all departments so that they stop in time, and putting back by itself a repair that an update could not join to the new file.
- Keeping all texts written by Javis, and orders counted twice, out of the list of orders.
- Repairs for broken text in the master window when its size changes, and for a slow screen when much is going on.
- A restart of a whole department by its head, and a notice why a new department waits after an update.
- The 3D office app, and a mark that shows how many helpers each worker is using.
- A repair for the false notice that a quietly waiting worker has stopped, and finding more of the false reports of finished work.
- Keeping a seat that was sent home from being called back by an automatic path.
- Repairs for small, rare faults of display and waiting, and for one forecast that stops when the disk is full.
- Three devices for the work of the workers: tests are written first, tests run again before the end, and the steps are kept in order.
- A second try on a night when the research failed, and a line that says why there is no morning report.

## What We Could Not Check

- Install, update and a restart of the computer were not tried on a real Windows PC. Only the automatic tests ran, on Windows machines at GitHub.
- Six repairs of this release were not measured on Windows: reading waiting messages again, restarting a department seat that stands empty, what the start check says about rule files, the rules for a seat that starts late or is cleared twice, and the limit on which files the CSO may write.
- When this was written, we had not taken a real Mac with departments from 0.15.5 to 0.15.6 and back to 0.15.5 from beginning to end.
- We repaired the update so that no rule file vanishes. In our automatic tests none did, but when this was written it had not been checked in an update on a real Mac.
