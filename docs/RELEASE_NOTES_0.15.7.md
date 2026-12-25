# cys 0.15.7 릴리스 노트

- 0.15.7 은 0.15.6 에 고친 것 세 가지를 더한 판입니다. 그 밖에는 0.15.6 과 같습니다.
- 고친 것 1: 창 안의 글이 창 너비에 맞습니다. 0.15.6 에서는 좁은 창의 글이 오른쪽에서 잘려 보였습니다.
- 고친 것 2: Codex 직원이 제 부서의 워크스페이스 안에 제 자리를 가집니다. 창은 한 줄에 많아야 세 개가 나란히 놓이고, 나머지는 그 아래에 놓입니다. 0.15.6 은 Codex 직원을 워크스페이스 목록에 따로 띄웠습니다. 그 창은 0.15.7 을 처음 켤 때 제 부서로 돌아갑니다. 끌어서 창을 옮기거나 너비를 바꾸신 워크스페이스에 글자 60칸보다 좁은 창이 있으면, 0.15.7 을 처음 켤 때 한 번 저절로 표준 배치로 정렬됩니다. 그 뒤에 바꾸신 너비는 그대로 둡니다.
- 고친 것 3: Windows 에서 cys.exe 가 없어지면 앱이 알아차립니다. 곁에 같은 판의 온전한 사본이 있으면 한 번 되돌려 놓고, 없으면 무엇을 하시면 되는지 알려 줍니다. 0.15.6 에서는 "cys pack-update 실행 실패 (cys.exe): program not found" 라고만 나왔습니다.
- 지금 이 문구가 나오시는 분: 앱의 업데이트 창에서 '본체 패치 설치'를 누르세요. '이전 대화로 돌아갈 좌석' 창이 한 번 더 나오면 '계속'을 누르세요. 그것이 안 되면 cys_0.15.7_x64-setup.exe 를 받아 실행하고, 설치 창에서 "Do not uninstall" 을 고르세요. 처음에는 "Uninstall before installing" 이 골라져 있으니 꼭 바꾸세요. 새 팩은 다시 켜질 때 저절로 들어가고, 설정과 대화 기록은 그대로 남습니다.
- cys.exe 가 또 없어지면: Windows 보안 → 바이러스 및 위협 방지 → 보호 기록에서 cys.exe 가 적힌 항목을 찾아 '복원'을 고르고, 다시 위협으로 나오면 '장치에서 허용'을 고르세요. 허용은 이 파일을 믿는다는 뜻이니 직접 결정하세요.
- 실제 Windows PC 에서는 해 보지 않았습니다. GitHub 의 Windows 컴퓨터에서 자동 시험만 돌렸습니다. 파일이 없어질 수 있는 길 하나를 설치기에서 찾아 막았지만, 사용자의 컴퓨터에서 cys.exe 가 왜 없어졌는지는 아직 확인하지 못했습니다.
- 업데이트하면 일하던 좌석이 닫혔다가 다시 열리니, 저장하지 않은 작업은 먼저 저장하세요. Windows 에서는 업데이트한 뒤 위쪽의 [↻ 재시작] 을 누르셔야 새 판으로 바뀝니다.
- 0.15.5 나 그 전 판에서 올리시면 0.15.6 릴리스 노트도 읽어 주세요: https://github.com/idoforgod/cys-terminal/blob/main/docs/RELEASE_NOTES_0.15.6.md
- 0.15.6 의 알려진 결함과 한계는 위의 세 가지 말고는 그대로입니다: https://github.com/idoforgod/cys-terminal/blob/main/docs/KNOWN-FAULTS-0.15.6.md

# cys 0.15.7 Release Notes

- 0.15.7 is 0.15.6 plus three repairs. Everything else is the same as in 0.15.6.
- Repair 1: the text fits the pane. In 0.15.6 the text of a narrow pane was cut off on the right.
- Repair 2: the Codex worker has a place of its own inside the workspace of its department. At most three panes stand side by side; the others stand below them. 0.15.6 put it into the list of workspaces as an entry of its own. That pane goes back into its department when 0.15.7 starts for the first time. If a workspace in which you moved panes or dragged widths has a pane narrower than 60 columns, 0.15.7 puts it into the standard arrangement once, by itself, when it starts for the first time. Widths that you drag after that stay as they are.
- Repair 3: on Windows the app notices when cys.exe is gone. If a whole copy of the same version lies beside it, the app puts it back once; if not, it tells you what to do. 0.15.6 only said "cys pack-update 실행 실패 (cys.exe): program not found".
- If you see that message now: press '본체 패치 설치' (install the app update) in the update window of the app. If one more window comes, '이전 대화로 돌아갈 좌석' (seats that go back to an earlier conversation), press '계속' (continue). If that does not work, download cys_0.15.7_x64-setup.exe, run it and choose "Do not uninstall" in the setup window. "Uninstall before installing" is chosen at first, so be sure to change it. The new pack goes in by itself at the next start, and your settings and conversations stay.
- If cys.exe is gone again: in Windows Security → Virus & threat protection → Protection history find the entry that names cys.exe and choose "Restore"; if it is reported again, choose "Allow on device". Allowing it means that you trust this file, so decide for yourself.
- Not tried on a real Windows PC. Only the automatic tests ran, on Windows machines at GitHub. We found and closed one way in the installer by which the file can vanish, but why cys.exe went missing on users' computers is not yet known.
- An update closes the working seats and opens them again, so save unsaved work first. On Windows, press [↻ 재시작] (restart) at the top after the update, or the old version goes on running.
- If you come from 0.15.5 or older, please read the notes of 0.15.6 as well: https://github.com/idoforgod/cys-terminal/blob/main/docs/RELEASE_NOTES_0.15.6.md
- Apart from these three, the known faults and limits of 0.15.6 are unchanged: https://github.com/idoforgod/cys-terminal/blob/main/docs/KNOWN-FAULTS-0.15.6.md
