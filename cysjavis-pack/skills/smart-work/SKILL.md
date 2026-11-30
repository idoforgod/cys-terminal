---
name: smart-work
description: 똑똑하게 일하는 네 도구 — AI가 실패한 내 업무를 평가 폴더에 모아 새 모델마다 다시 돌리고(javis_evalbox.py), 단계를 잇기 전에 연쇄 성공률을 계산하고(javis_step_odds.py), 긴 위임 브리프에 원재료를 넘기고(javis_brief_lint.py 규칙 ⑤), 세션 시작 규칙 파일의 크기를 잰다(javis_inject_budget.py). 각 교훈은 1차 출처의 말로만 싣는다. "평가 폴더 / eval 폴더 / 새 모델 재평가 / 단계 성공률 / 워크플로우냐 에이전트냐 / 브리프 재료 / 규칙 파일 크기 / smart work" 트리거.
---

# smart-work — 똑똑하게 일하는 네 도구

네 도구는 모두 팩의 `bin/` 에 들어 있고 표준 라이브러리만 쓴다. 모델을 부르지 않고 네트워크에 나가지 않는다.
교훈 문장마다 1차 출처를 바로 아래 `출처:` 줄에 단다. 출처에 없는 수치·표현은 싣지 않는다.

## 1. 평가 폴더 — javis_evalbox.py

언제: AI가 실제 업무에서 실패했을 때 그 업무를 사례로 남긴다. 새 모델이 나오면 남긴 사례를 그 모델로 다시 돌려,
무엇이 이제 되는지 자기 업무로 확인한다.

교훈: 기대 결과와 판정 기준이 붙은 프롬프트 폴더를 두고, 새 모델마다 그 폴더를 돌린다. AI가 못 한 일은 다음 AI를 위한 평가가 된다.
출처: Tobi Lütke, Acquired 팟캐스트(2025-09-18) — "It’s literally a folder of prompts with expected and judged results. I run it against every model." / "If AI is bad at the thing that you asked it to do, now you have an eval for the next AI that’s coming out."

```bash
B="${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/javis_evalbox.py"
python3 "$B" add --id report-0412 --task-file task.md --expect-file expect.md --judge "세 원인을 각각 근거 줄과 함께" --failed-on <모델 id>
python3 "$B" due --model <새 모델 id>        # 이 모델로 아직 안 돌린 사례
python3 "$B" record report-0412 --model <새 모델 id> --verdict pass|fail [--evidence 결과파일]
python3 "$B" list ; python3 "$B" show report-0412
```

- 사례 = 실패한 업무(task), 기대 결과(expect), 판정 방법(judge). 기록 = 모델 id, 판정, 날짜.
- 저장 위치는 `~/.cys/state/evalbox` 하나다(사례에 개인 업무가 들어갈 수 있어 팩·바탕화면·iCloud 밖, 이 컴퓨터 안에만 둔다).
- 지우거나 덮어쓰지 않는다: 같은 id 는 거부되고, 기록은 한 줄씩 덧붙는다. 쓰는 쪽은 모두 잠금을 잡는다.
- 사례 본문이 나중에 비거나 바뀌면 `DAMAGED` 로 표시되고 그 사례에는 판정을 기록하지 않는다.

## 2. 단계 성공률 — javis_step_odds.py

언제: 여러 단계를 사람 확인 없이 이어 붙이기 전에(에이전트에게 통째로 맡길지, 단계마다 관문을 둔 워크플로우로 만들지 정할 때).

교훈: 에이전트는 자율적인 만큼 비용이 들고 오류가 쌓일 수 있다. 가장 단순한 방법부터 찾고, 필요할 때만 복잡도를 올린다.
출처: Anthropic, "Building effective agents"(엔지니어링 글, 2024-12-19) — "The autonomous nature of agents means higher costs, and the potential for compounding errors." / "we recommend finding the simplest solution possible, and only increasing complexity when needed. This might mean not building agentic systems at all."

교훈: 잘 정의된 일은 워크플로우가, 유연성과 모델의 판단이 필요한 일은 에이전트가 맞다.
출처: 같은 글 — "workflows offer predictability and consistency for well-defined tasks, whereas agents are the better option when flexibility and model-driven decision-making are needed at scale."

```bash
python3 "${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/javis_step_odds.py" --p 0.95 --steps 5
# ungated 77.4 % · gated 96.4 % · verdict ADD-GATES (단계마다 확인을 넣어라)
```

- 판정: `AGENT`(확인 없이도 목표 충족) · `ADD-GATES`(단계마다 확인을 넣어야 충족) · `SPLIT`(확인을 넣어도 미달 — 사슬을 줄이거나 단계 성공률을 올린다).
- 목표 성공률(기본 0.9)과 관문 적발률(기본 0.9)은 이 도구의 기본값, 곧 우리 값이다. 위 글은 수치를 주지 않는다.
- 0.9 를 열 번 곱하면 약 0.35 라는 계산은 산수이지 출처의 수치가 아니다.

## 3. 브리프에 원재료 — javis_brief_lint.py 규칙 ⑤

언제: 남에게 일을 넘기는 브리프(티켓·리뷰 요청·sub-agent 지시서)를 쓸 때.

교훈: 과제를 그럴듯하게 풀 수 있을 만큼의 맥락을 모두 준다 — 말로 설명하기보다 원재료(데이터, 금지 목록, 가장 잘된 예시)를 넘긴다.
출처: Tobi Lütke, X(2025-06-19) — "I really like the term “context engineering” over prompt engineering. It describes the core skill better: the art of providing all the context for the task to be plausibly solvable by the LLM."

```bash
python3 "${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/javis_brief_lint.py" lint 브리프.md
```

- 2048 바이트(우리 기준) 이상인 브리프가 재료 필드(`재료:`·`## Materials` 등)도, 파일 경로도, URL 도 가리키지 않으면 경고 한 줄을 낸다.
- 경고만 한다. 짧은 브리프는 검사하지 않고, 이 규칙 때문에 위임이 거부되는 일은 없다.

## 4. 규칙 파일 크기 — javis_inject_budget.py

언제: 세션 시작 알림에 soul 비대 경고가 떴을 때, 또는 규칙 파일(soul·역할 지침·기억 색인·CLAUDE.md)에 한 줄을 더하기 전에.

교훈: 매 세션 읽히는 규칙 파일은 짧게 유지한다. 길수록 맥락을 더 쓰고 지키는 정도가 떨어진다.
출처: Claude Code 문서(memory, "Write effective instructions") — "target under 200 lines per CLAUDE.md file. Longer files consume more context and reduce adherence."

```bash
python3 "${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/javis_inject_budget.py"     # 파일별 바이트·줄 수·예산, 큰 절부터
```

- 예산: 파일마다 200줄(문서의 CLAUDE.md 목표를 네 파일에 적용한 것은 우리 선택), soul 은 세션 시작 훅의 캡 32768 바이트도 함께 본다.
- 세션 시작 알림은 soul 이 캡을 넘을 때 이미 나오는 비대 경고 줄 끝에 이 도구 명령을 덧붙일 뿐, 줄을 새로 만들지 않는다. 캡 아래면 아무것도 바뀌지 않는다.
- 도구는 읽기만 한다. 규칙 파일을 지우거나 줄이거나 옮기거나 고쳐 쓰지 않는다 — 무엇을 줄일지는 오너가 정한다.
