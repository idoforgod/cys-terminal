# cys 0.15.10 릴리스 노트

- 0.15.10 은 0.15.8 에서 네 가지를 고친 판입니다. 그 밖에는 0.15.8 과 같습니다. 0.15.9 는 공개하지 않았습니다.
- 고친 것 1 (Windows): /clear 로 새 대화를 시작한 뒤 cys 를 다시 시작하면 옛 대화가 다시 열릴 수 있었습니다. 이제 새 대화가 열립니다.
- 고친 것 2 (Windows): cys 는 좌석이 일하는 동안 저장된 대화가 지금 대화와 같은지 스스로 확인합니다. Windows 에서는 저장된 대화가 틀려 있어도 이 확인이 바로잡지 못했습니다. 이제 맥에서처럼 바로잡습니다.
- 예외 (Windows): 사용자 폴더 이름에서 소문자 claude 바로 뒤에 빈칸이 오면(예: C:\Users\claude Kim) 고친 것 1과 2가 듣지 않을 수 있습니다. 그런 컴퓨터에서는 다시 시작하면 0.15.8 에서처럼 옛 대화가 열릴 수 있습니다.
- 고친 것 3 (Windows): 워커나 리뷰어의 창에서 Claude 가 끝나 창만 비어 있을 때, 같은 폴더에서 새 창을 열고 Claude 를 시작해도 그 창이 비어 있는 역할을 이어받지 못했습니다. 이제 맥에서처럼 이어받습니다. 그렇게 비어 있는 창이 둘 이상이면 맥에서처럼 어느 것도 이어받지 않습니다. 마스터와 CSO 의 역할은 전처럼 저절로 넘어가지 않습니다.
- 맥에는 이 세 가지 문제가 없었습니다.
- 고친 것 4 (맥과 Windows): 시작할 때 쓰는 cys 의 파일이 바뀌어 있으면, 업데이트가 그 파일 대신 새 버전의 파일을 쓰고 바뀌어 있던 파일은 사본으로 보관하는 경우가 있습니다. 지금까지는 앱이 이것을 알려 주지 않았습니다. 이제 어느 파일인지, 사본이 어디에 있는지를 업데이트할 때 한 번 알려 줍니다. 부서가 따로 쓰는 파일이 바뀐 경우와 「팩 무중단 적용」만 한 경우에는 이 알림이 나오지 않습니다.
- Windows 에서 고친 것은 GitHub 의 Windows 컴퓨터에서 시험용 Claude 로 확인했습니다. 일반 사용자의 Windows PC 에서는 확인하지 않았습니다.
- 업데이트하기 전에 이미 옛 대화로 저장되어 있던 좌석은 그 좌석을 다시 시작할 때까지 그대로입니다. 다시 시작한 뒤부터는 /clear 할 때마다 새 대화가 바르게 저장됩니다. Windows 에만 해당합니다. 이미 그렇게 잘못 저장된 좌석이 있다면, 업데이트하기 전에 cys restore-check 를 실행하세요. 좌석 이름이 나오지 않으면 아무것도 하지 않으셔도 됩니다. 좌석 이름이 나오면 함께 나오는 명령을 따로 보관해 두세요. 다시 시작한 뒤 그 좌석은 비어 있거나 옛 대화를 엽니다. 옛 대화가 열려 있으면 거기에 /exit 를 입력한 다음 그 창을 닫으세요. 그런 다음 앱에서 새 창을 열고 거기에서 보관해 둔 명령을 실행하세요. 다시 한 번 재시작하시려면 그 전에 1분을 기다리세요. 옛 대화도 새 대화도 지워지지 않습니다. 나중에 다시 시작한 뒤 좌석이 또 비어 있으면, Control Center 의 "승인 Feed" 탭에서 그 좌석 이름이 적힌 가장 최근의 "Seat held" 카드를 찾아, 거기에 나오는 명령을 새 창에서 실행하세요.
- 업데이트하면 일하던 좌석이 닫혔다가 다시 열리니, 저장하지 않은 작업은 먼저 저장하세요. Windows 에서는 업데이트한 뒤 위쪽의 [↻ 재시작] 을 누르셔야 새 판으로 바뀝니다.
- 0.15.7 이나 그 전 판에서 올리시면 0.15.8 릴리스 노트도 읽어 주세요: https://github.com/idoforgod/cys-terminal/blob/main/docs/RELEASE_NOTES_0.15.8.md
- 0.15.6 이나 그 전 판에서 올리시면 0.15.7 릴리스 노트도 읽어 주세요: https://github.com/idoforgod/cys-terminal/blob/main/docs/RELEASE_NOTES_0.15.7.md
- 0.15.5 나 그 전 판에서 올리시면 0.15.6 릴리스 노트도 읽어 주세요: https://github.com/idoforgod/cys-terminal/blob/main/docs/RELEASE_NOTES_0.15.6.md
- 알려진 결함과 한계는 0.15.8 과 같습니다: https://github.com/idoforgod/cys-terminal/blob/main/docs/KNOWN-FAULTS-0.15.6.md

# cys 0.15.10 Release Notes

- 0.15.10 is 0.15.8 plus four repairs. Everything else is the same as in 0.15.8. 0.15.9 was not released.
- Repair 1 (Windows): after /clear had started a new conversation, a restart of cys could open the old conversation again. Now it opens the new one.
- Repair 2 (Windows): while a seat works, cys checks by itself whether the saved conversation is the present one. On Windows this check did not put a wrong one right. Now it does, as on macOS.
- Exception (Windows): if the name of your user folder holds the word claude in small letters directly before a space (example: C:\Users\claude Kim), repairs 1 and 2 may not work. A restart can then still open the old conversation, as in 0.15.8.
- Repair 3 (Windows): when Claude had ended in the window of a worker or a reviewer and the window stood empty, a new window with Claude in the same folder did not take over the empty role. Now it does, as on macOS. If two or more such windows stand empty, none is taken over, as on macOS. The roles of the master and the CSO do not pass over by themselves, as before.
- macOS did not have these three faults.
- Repair 4 (macOS and Windows): when a file that cys uses at its start had been changed, an update may use the file of the new version instead and keep the changed one as a copy. Until now the app did not say so. Now it says once, at the update, which file it is and where the copy lies. It does not say so for the files a department has of its own, nor after "팩 무중단 적용" (update of the rule pack alone).
- The Windows repairs were checked on GitHub's Windows machines with a stand-in for Claude, not on a user's own Windows PC.
- A seat whose saved conversation was already the old one before the update stays so until that seat is started again. From then on every /clear is saved rightly. Windows only. If a seat was already wrong: before you update, run cys restore-check. If it names no seat, you need do nothing. If it names one, keep the command it prints. After the restart that seat stays empty or opens the old conversation. If the old one is open, type /exit there and then close that window. Then open a new window of the app and run the kept command in it. Wait one minute before you restart again. Neither conversation is deleted. If a seat is empty again after a later restart, open the tab "승인 Feed" (approval feed) in the Control Center, find the newest "Seat held" card with the name of that seat, and run the command it shows in a new window.
- An update closes the working seats and opens them again, so save unsaved work first. On Windows, press [↻ 재시작] (restart) at the top after the update, or the old version goes on running.
- If you come from 0.15.7 or older, please read the notes of 0.15.8 as well: https://github.com/idoforgod/cys-terminal/blob/main/docs/RELEASE_NOTES_0.15.8.md
- If you come from 0.15.6 or older, please read the notes of 0.15.7 as well: https://github.com/idoforgod/cys-terminal/blob/main/docs/RELEASE_NOTES_0.15.7.md
- If you come from 0.15.5 or older, please read the notes of 0.15.6 as well: https://github.com/idoforgod/cys-terminal/blob/main/docs/RELEASE_NOTES_0.15.6.md
- The known faults and limits are the same as in 0.15.8: https://github.com/idoforgod/cys-terminal/blob/main/docs/KNOWN-FAULTS-0.15.6.md
