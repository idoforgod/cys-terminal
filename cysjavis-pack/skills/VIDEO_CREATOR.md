# cys-video-creator — 영상 자동제작 스킬 묶음 (cysjavis 기본 탑재)

주제 한 문장 → 업로드 가능한 유튜브 영상(모션그래픽 + 생성형 B-roll + 음악
+ 썸네일)을 end-to-end로 자동 제작하는 Claude Code 스킬 묶음. 사람 편집자가 만든 것처럼 보이는
결과물을 **결정론적 파이프라인 + 단계별 검증 게이트**로 만든다.

cysjavis pack에 임베드돼 모든 머신에 기본 배포되고(바이너리 동봉), preflight **C26**이
네이티브 Claude Code(/goal) 발견을 위해 프로필 skills/ 로 심링크한다.

## 아키텍처 — 대표 7기둥 + 하위 (우리 제작 26종 + 공식 벤더 채택)

오케스트레이터 `youtube-video-pipeline`이 기둥을 순서대로 굴리고 단계 사이 게이트를 강제한다.

| # | 대표 스킬 | 하위 스킬 | 제작/채택 |
|---|---|---|---|
| 1 | `script-writer` | research·structure·factcheck·voice-prep | 제작(rep+4) |
| 2 | `voice-local` (로컬 TTS — 종량제 0) | — | 제작 |
| 3 | (아바타 — 제거됨: HeyGen 유료 API, 2026-12 주인 지시) | — | — |
| 4 | `media-gen` (생성형 B-roll·이미지) | image·edit·video·upscale·thumbnail | 제작(rep+5) |
| 5 | `video-stitch` (편집·합성) | compositing·broll·captions | 제작(rep+3) |
| 6 | `audio-post` (음악·믹스) | music·mix | 제작(rep+2) |
| 7 | `video-verify` | visual·timing·audio-sync·final-gate | 제작(rep+4) |
| — | 모션그래픽(HTML→MP4) | — | **이번 판에는 도구 없음**(아래 「모션그래픽」 절) |

공통 규약: `suite-runtime-keys`(키 런타임 입력·deny-by-default) · `cost-preview-confirm`(유료
호출 사전 비용 확인) · 오케스트레이터 `youtube-video-pipeline`. **우리 제작 26종.**

운영 기법(레퍼런스 영상에서 채택, 전 기둥 소급): ①유료 호출 전 비용 미리보기+확인
②API 제한 자기교정 후 재시도 ③거친 의도→모델 최적 프롬프트 재작성.

## 통합 (cysjavis 기본 탑재)

- **배포**: `cysjavis-pack/skills/`에 임베드(단일 진실원천) → build.rs 자동 임베드 → 데몬이
  `~/.cys/pack/skills`에 설치 → cys 노드는 디렉티브 색인 주입으로 발견.
- **C26 preflight**(비차단·옵트인 능력): 기계(`--fix`)가 우리 26종을 프로필로 심링크 +
  FFmpeg 점검(합성용). 외부 벤더 스킬 설치 안내는 없다. API 키는 사람 단계 WARN.

## 선결 조건 (영상 제작 시)

- **런타임 키**(보급용 — 하드코딩 안 함): `FAL_KEY`.
  없으면 해당 단계가 deny-by-default로 멈추고 정확히 안내(C26 WARN).
- **도구**: FFmpeg(합성), Python 3.
- **플랜**: fal.ai 프리페이드 크레딧.

## 사용

```
/youtube-video-pipeline  "Claude Fable 5 출시와 강점을 설명하는 2~4분 영상"
```
또는 `/goal`에게 영상 제작 목표를 주면 이 파이프라인이 하위 목표가 된다.

---

# 채택한 공식 벤더 스킬 · 출처 · 실측 근거

raw API 기계는 **벤더 공식 자산**을 채택하고(재제작 금지·드리프트 방지), 우리
스킬은 그 위에 *파이프라인 정책*(올바른 청킹·stitching·비용 가드·검증 게이트·합성 규칙)을 얹는다.

## 모션그래픽 (이번 판에는 제공하는 도구가 없다)
- 이번 판의 팩은 모션그래픽(차트·키네틱 텍스트·카드를 HTML로 써서 MP4로 렌더하는 단계)을 만드는
  도구를 싣지도 권하지도 않는다.
- 쓰지 않는 것 — HyperFrames(HeyGen의 도구): CLI와 프로젝트 생성(`init`)이 크레딧 과금 스킬로
  안내한다(owner rule: no paid API). `init`은 상류 AGENTS.md·CLAUDE.md를 새 작업 폴더에 써서 상류
  스킬과 `/media-use`로 보내고, `preview`·`render`도 상류 스킬 설치 안내를 출력한다.
- 잃는 것: 팩이 안내하던 모션그래픽 경로(HTML→MP4). 그대로 되는 것: 컷 편집·합성(`video-stitch`),
  자막, B-roll·이미지 생성(`media-gen`, fal), 로컬 음성(`voice-local`), 음악·믹스(`audio-post`),
  검증(`video-verify`). 직접 렌더해 둔 그래픽 클립은 `edit_decisions.json`의 graphic 트랙으로 넣을 수
  있다(타임라인 계약은 그대로다). 팩은 그 클립을 만드는 방법을 안내하지 않는다.
- 근거: 상류 커밋 0910e94c 실측(PVR FIX1 UPSTREAM-SCOPE · FIX2 NO-INIT-SCOPE).

## fal.ai (생성형 비주얼 — 4번 기둥)
- 이미지·영상 모델 애그리게이터. 키 `FAL_KEY`(헤더 `Authorization: Key`). 큐 `queue.fal.run`,
  모델은 경로(`fal-ai/nano-banana-pro`·`.../edit`·`fal-ai/kling-video/.../image-to-video`·
  `bytedance/seedance-2.0/image-to-video`·`fal-ai/topaz/upscale/video`). 표준 루프 업로드→제출→
  폴링→다운로드. **새 모델=경로만 교체**. 공식 MCP `mcp.fal.ai/mcp`·SDK `@fal-ai/client`/`fal-client`·
  커뮤니티 스킬 `fal-ai-community/skills`. 사전 비용추산 API `POST api.fal.ai/v1/models/pricing/estimate`.
  스키마는 모델별 상이 → 런타임 조회(하드코딩 금지). 출처: fal.ai/docs · fal.ai/models

## 라이선스
fal 커뮤니티 스킬=MIT. 벤더 자산은 vendoring하지 않는다(fal은 API 호출). 조사 2026-06-13 ·
HyperFrames 재조사 2026-12-03(사용하지 않음 — 위 「모션그래픽」 절).
