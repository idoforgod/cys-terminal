# cys 0.15.7 릴리스 노트

0.15.7 은 0.15.6 에 고친 것 세 가지를 더한 판입니다. 그 밖에는 0.15.6 과 같습니다.

이 글에서 '좌석'은 일하는 AI 직원 한 자리이고, '부서'는 사용자가 더 만든 사무실입니다.

## 고친 것

1. **창 안의 글이 창 너비에 맞습니다.** 0.15.6 에서는 좁은 창의 글이 오른쪽에서 잘려 보였습니다. 이제 글은 창 너비에 맞추어 나옵니다. 창의 크기를 바꾸어도 다시 맞춥니다.
2. **Codex 직원이 제 부서 안에 있습니다.** 0.15.6 은 Codex 직원을 워크스페이스 목록에 따로 띄웠습니다. 이제 같은 부서의 워크스페이스 안에서, 위아래로 긴 칸 하나를 혼자 씁니다. 0.15.6 에서 따로 떠 있던 Codex 창은 0.15.7 을 처음 켤 때 제 부서로 돌아갑니다.
3. **Windows 에서 cys.exe 가 없어지면 앱이 알려 줍니다.** 0.15.6 에서는 "cys pack-update 실행 실패 (cys.exe): program not found" 라고만 나왔습니다. 이제 앱이 켜질 때와 업데이트하기 전에 이 파일이 있는지 봅니다. 곁에 같은 판의 온전한 사본이 있으면 한 번 되돌려 놓습니다. 없으면 무엇이 없어졌고 무엇을 하시면 되는지 창으로 알려 줍니다.

## 지금 Windows 에서 cys.exe 가 없으신 분

"cys pack-update 실행 실패 (cys.exe): program not found" 는 자비스 폴더에서 `cys.exe` 가 없어졌다는 말입니다. 설정과 대화 기록은 다른 폴더(`%USERPROFILE%\.cys`)에 있어 아래 순서로 지워지지 않습니다.

1. 0.15.7 설치 파일을 받아 실행합니다: https://github.com/idoforgod/cys-terminal/releases/download/v0.15.7/cys_0.15.7_x64-setup.exe
2. 설치 창에서 "Do not uninstall" 을 고르고 Next 를 누릅니다. 처음에는 "Uninstall before installing" 이 골라져 있으니 꼭 바꾸세요.
3. 파일 탐색기 주소창에 `%LOCALAPPDATA%\cys` 를 붙여 넣고 Enter 를 누릅니다. `cys`(또는 `cys.exe`)가 보이면 자비스 창을 닫고 다시 켭니다. 새 팩은 켜질 때 저절로 들어갑니다.
4. `cys` 가 또 없어졌으면 Windows 보안 → 바이러스 및 위협 방지 → 보호 기록을 엽니다. `cys.exe` 가 적힌 항목이 있으면 백신이 가져간 것입니다. 그 항목의 '작업'에서 '복원'을 고르고, 다시 위협으로 나오면 '장치에서 허용'을 골라야 파일이 남습니다. 허용은 이 파일을 믿는다는 뜻이니 직접 결정하세요. 자비스는 Windows 의 보안 기능을 끄지 않습니다.
5. 그래도 안 되면 https://github.com/idoforgod/cys-terminal/issues 에 3번 폴더의 사진과 그 폴더에 있는 `cys-path-repair-hook.txt` 내용을 적어 주세요. 폴더를 통째로 올리지는 마세요. 작업 기록이 들어 있습니다.

## 알아 두실 것

- 창이 아주 좁으면(한 줄에 60칸 아래) 자비스가 그 창에 뜬 질문이나 상태를 잘못 읽을 수 있습니다. 일을 맡긴 직원의 창은 넓게 두세요.
- 실제 Windows PC 에서는 해 보지 않았습니다. GitHub 의 Windows 컴퓨터에서 자동 시험만 돌렸습니다. 사용자의 컴퓨터에서 cys.exe 가 왜 없어졌는지는 아직 확인하지 못했습니다. 백신이 가져갔을 가능성이 가장 큽니다.
- 이 글을 쓸 때까지, 앱의 업데이트 단추로 0.15.6 을 0.15.7 로 올려 보지 못했습니다.
- 업데이트하면 일하던 좌석이 닫혔다가 다시 열립니다. 저장하지 않은 작업은 먼저 저장하세요. Windows 에서는 업데이트한 뒤 위쪽의 [↻ 재시작] 을 누르셔야 새 판으로 바뀝니다.
- 0.15.5 나 그 전 판에서 올리시면 0.15.6 릴리스 노트도 읽어 주세요: https://github.com/idoforgod/cys-terminal/blob/main/docs/RELEASE_NOTES_0.15.6.md
- 위의 세 가지 말고는 0.15.6 의 알려진 결함과 한계가 이 판에도 그대로입니다: https://github.com/idoforgod/cys-terminal/blob/main/docs/KNOWN-FAULTS-0.15.6.md
- 0.15.5 로 돌아가는 순서는 https://github.com/idoforgod/cys-terminal/blob/main/docs/GOING-BACK-0.15.6.md 에 있습니다. 0.15.6 에서 쓴 글이고, 0.15.7 에서는 해 보지 않았습니다.

---

# cys 0.15.7 Release Notes

0.15.7 is 0.15.6 plus three repairs. Everything else is the same as in 0.15.6.

A "seat" is the place of one AI worker, a "department" is a further office you have made.

## Repaired

1. **The text fits the pane.** In 0.15.6 the text of a narrow pane was cut off on the right. Now it is laid out to the width of the pane, and again when you change the size.
2. **The Codex worker stands inside its own department.** 0.15.6 put it into the list of workspaces as an entry of its own. Now it has one full-height column to itself in the workspace of its department. Codex panes that 0.15.6 had put outside go back into their department when 0.15.7 starts for the first time.
3. **On Windows the app tells you when cys.exe is gone.** 0.15.6 only said "cys pack-update 실행 실패 (cys.exe): program not found". Now the app looks for this file at its start and before an update. If a whole copy of the same version lies beside it, the app puts it back once. If not, a window says what is missing and what to do.

## If cys.exe is missing on your Windows PC now

"cys pack-update 실행 실패 (cys.exe): program not found" means that `cys.exe` is gone from the Javis folder. Your settings and conversations are in another folder (`%USERPROFILE%\.cys`); the steps below do not delete them.

1. Download the 0.15.7 setup file and run it: https://github.com/idoforgod/cys-terminal/releases/download/v0.15.7/cys_0.15.7_x64-setup.exe
2. In the setup window choose "Do not uninstall" and press Next. "Uninstall before installing" is chosen at first, so be sure to change it.
3. Paste `%LOCALAPPDATA%\cys` into the address bar of the File Explorer and press Enter. If you see `cys` (or `cys.exe`), close Javis and open it again. The new pack goes in by itself at the start.
4. If `cys` is gone again, open Windows Security → Virus & threat protection → Protection history. If an entry names `cys.exe`, the virus scanner took it. Choose "Restore" under "Actions"; if it is reported again, the file stays only if you choose "Allow on device". Allowing it means that you trust this file, so decide for yourself. Javis does not switch off any security function of Windows.
5. If that does not help, write to https://github.com/idoforgod/cys-terminal/issues with a picture of the folder of step 3 and the content of `cys-path-repair-hook.txt` in it. Do not upload the whole folder: it holds records of your work.

## Good to know

- In a very narrow pane (under 60 characters a line) Javis can misread a question or a state shown there. Keep the pane of a worker that has work wide.
- Not tried on a real Windows PC. Only the automatic tests ran, on Windows machines at GitHub. Why cys.exe went missing on users' computers is not yet known; most likely a virus scanner took it.
- When this was written, the update from 0.15.6 to 0.15.7 with the button in the app had not been tried.
- An update closes the working seats and opens them again. Save unsaved work first. On Windows, press [↻ 재시작] (restart) at the top after the update, or the old version goes on running.
- If you come from 0.15.5 or older, please read the notes of 0.15.6 as well: https://github.com/idoforgod/cys-terminal/blob/main/docs/RELEASE_NOTES_0.15.6.md
- Apart from these three, the known faults and limits of 0.15.6 hold for this version too: https://github.com/idoforgod/cys-terminal/blob/main/docs/KNOWN-FAULTS-0.15.6.md
- The way back to 0.15.5 stands in https://github.com/idoforgod/cys-terminal/blob/main/docs/GOING-BACK-0.15.6.md. It was written for 0.15.6 and has not been tried with 0.15.7.
