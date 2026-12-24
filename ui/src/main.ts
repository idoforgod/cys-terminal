// cys UI — xterm.js panes over the cysd socket (thin client).
// 세션 영속은 구조로 해결: 세션(PTY)은 데몬 소유, UI는 attach만 한다.

import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import { imeStep, initialImeState, isHangulText, type ImeEvent } from "./ime";
import { shellQuote } from "./shellquote";
import { dupRoleCounts, paneTitle, paneDetails, orderListSuffix } from "./panetitle";
import { baseName, insertionText, isStreaming, splitPath, classifyPathCheck, pathCheckToast } from "./ftdrop";
import { dropPointToCss, dropPlatformFromUserAgent, dropDebugDetail, isDropDebugEnabled } from "./droppoint";
import {
  handoffAckPath,
  handoffInstruction,
  originCloseVerdict,
  parseEnqueueReceipt,
  pickLaunchedAgentSid,
  transferRetryAction,
  transferTrees,
  type CloseVerdict,
  type SurfaceRow,
  type TransferRecord,
} from "./transfer";
import {
  INITIAL_UPDATE_STATE,
  binFromCheck,
  packFromCheck,
  packAfterInstalled,
  packAfterUpToDate,
  packAfterIncomplete,
  binActionable,
  packActionable,
  deriveUpdateView,
  type CheckResult,
  type UpdateState,
  type UpdateView,
} from "./updatestate";
import { planRestartInject, restartInvokeFailureReason } from "./restartplan";
import { agentInstallAutoFlow, agentInstallMenuFlow } from "./agentinstallmodal"; // AUTOINSTALL-A(0.15.3)
import { DEFAULT_BG, readableForeground } from "./theme";
import { reorderWorkspace, reorderGroup } from "./reorder";
import {
  classifyDrainVerifyFallback,
  drainVerifyFallbackToast,
  drainVerifyUnresponsiveLines,
  type DrainUnreachable,
} from "./drainverify";
import {
  classifyPendingFeed,
  parseOwnerNeedBody,
  CYCLE_VERIFY_NOTE,
  CYCLE_VERIFY_DISMISS_TITLE,
  feedCreatedToastTitle,
  isEndedSeatRequest,
  isConfirmableNotice,
  isBulkConfirmable,
  bulkConfirmSummary,
  isHeadOnlyProcedureKind,
  ENDED_SEAT_MARK,
  NOTICE_CONFIRM_LABEL,
  BULK_CONFIRM_MAX,
  BULK_CONFIRM_TITLE,
} from "./feedclass";
import {
  parseTeamProposal,
  buildTeamConfirm,
  teamCardText,
  teamCreateErrorText,
  TEAM_CREATE_KIND,
  type TeamSpec,
} from "./teamproposal";
import {
  deptPlaceholderLabel,
  deptSlugOfSocket,
  pickDeptWorkspace,
  isActiveDeptSocket,
  DEFAULT_SOCKET_KEY,
  deptLaunchName,
  restoreLaunchDecision,
  resolveDeptLaunchName,
  deptCloseAfterStop,
  tombReapErrorToast,
  type DeptStopResult,
  type DeptSwitchOutcome,
} from "./deptlabel";
import { purgeNameMatches, purgeMismatchHint, PURGE_INPUT_GUARDS } from "./purgeconfirm";
import {
  keepWorkspaceOnRestore,
  missingKnownWorkspaces,
  deadLiveSids,
  advanceGhostStrikes,
  scaleForPlatform,
  sameSocket,
} from "./wsreconcile";
// ★U2·U3(0.14.41 · WP-A1): 좌석 배치(대표 1/3)와 역할 자리 기억(재부팅 후 같은 칸 결속)의 순수부.
//   여기서는 배선만 한다 — 판정은 seatlayout.ts 하나에 있다(seatlayout.test.ts·seatbind.test.ts 가 잠근다).
import {
  ROLE_SLOT_GRACE_MS,
  adoptSeat,
  anchorHeadSafe,
  annotateRoles,
  csoMovePending,
  daemonIdentOf,
  dropHole,
  fillHole,
  generationChanged,
  holdPane,
  holeSidsOf,
  looksManual,
  moveCsoToSide,
  nextHoleSid,
  nodeShown,
  placeSeatSafe,
  reserveDeadline,
  restoreTree,
  roleLayout,
  roleSlotText,
  sanitizeRole,
  seatPriority,
  tidyHoles,
  type DaemonIdent,
  type LNode,
  type RoleOf,
} from "./seatlayout";
import {
  RESET_PHRASE,
  resetPhraseMatches,
  resetMismatchHint,
  resetNoticeLines,
  resetResultTitle,
  resetResultBody,
  freshStartLiveNotice,
  TRASH_KEEP_NOTICE,
  resetGateVerdict,
  isBootGateRefusal,
  type ResetGateInput,
  type ResetPreview,
  type ResetResult,
} from "./resetconfirm";
import {
  TRASH_ORDER_UNKNOWN,
  trashAgeLines,
  trashChips,
  trashMismatchHint,
  TRASH_DELETE_UNCERTAIN_TITLE,
  TRASH_PREVIEW_EXPIRED_CODE,
  TRASH_PREVIEW_WAIT_LINE,
  trashTransportReceipt,
  trashModalLines,
  trashOrderProgressText,
  trashOrderSeverity,
  trashOutcomeText,
  trashPhraseMatches,
  trashRefusalText,
  trashRequiredPhrase,
  trashSelectable,
  trashSizeText,
  trashUnavailableText,
  type TrashEntry,
  type TrashOrder,
} from "./trashconfirm";
import { ccEffectiveZoom } from "./ccscale";
import { pickCtx, isHotCtx } from "./ctxpick";
import { badgeCtxPart, fleetCtxCell, barCtxNoValue } from "./ctxrender";
import {
  SIG_STALE_MS,
  seatState,
  isHollowSeat,
  isUnregisteredRoleSeat,
  hollowGraceScaled,
  summarizeWsSigsSafe,
  wsSubBits,
  ceoActiveFromSigs,
  taskSeatView,
  taskSeatIsWorking,
  type SeatSig,
} from "./seatsig";
import { allowedAction, deptRow, failKind, fullId, hasId, nextSilence, otherDaemon, outcomeAfterError, restartQuestion, restartResult, sameDaemon, seatsBack, shownKeys, type DeptFacts, type DeptSeat, type Ident, type Silence } from "./deptrestart";
import { makeAlertsTracker, readAlerts, makeFeedSwitchScheduler, type AlertsView } from "./probefail";
import { clampWsbarWidth, clampWsbarFont, WSBAR_W_DEFAULT, WSBAR_FONT_STEP } from "./wsbar";
import {
  buildUsageBarModel,
  shouldFetchAccounts,
  windowView,
  acctAlias,
  acctKey,
  isOldObservation,
  isPreviousLogin,
  kpiCandidates,
  aggSeatRates,
  sanitizeHiddenKeys,
  sanitizeUsageMode,
  nextUsageMode,
  sanitizeFoldKeys,
  USAGE_MODE_LABEL,
  USAGE_HIDDEN_MAX,
  accountCardLabels,
  type AcctRow,
  type UsagePrimary,
  type UsageLine,
  type UsageViewMode,
} from "./usagebar"; // U1 사이드바 사용량 패널(순수 판정) + 0.14.43 별명·사용 중·숨기기·KPI 후보·전 좌석 폴백 집계
import { buildAcctIndex, buildWsAccountGroups, type SeatAcctSig, type AcctIndex } from "./seatacct"; // ★0.14.45 부서 카드 노드별 계정 줄(순수 판정)
import { planOfficeTab, repairOutcomeOf, type OfficeCtx } from "./officetab"; // 0.14.44 B5·B6 오피스 탭 안내(순수 판정)
import { alertsQuiet } from "./alertquiet"; // 0.14.51 TOAST 축 — 데몬 이벤트 출처의 사람 싱크를 끄는 단일 판정(순수)
import { installerLaunchFailure, INSTALLER_LAUNCH_FAILED_TOAST_ID, packUpdatedToast, packIncompleteToast, type PackUpdatedPayload, type PackIncompletePayload, planUpdateAttemptReport, sacPreflightText, UPDATE_FAILED_TOAST_ID } from "./updatenotice"; // 0.14.43 J2 업데이트 미설치 알림(순수 문구·판정 해석·토스트 id)·설치 전 스마트 앱 컨트롤 고지 · WU 설치 파일 실행 차단 알림
import { buildDeptCreatePlan, predictLegacyDeptName, type DeptCatalog, type DeptRegistry } from "./deptcreate"; // U17
import {
  deptPendingText,
  deptProgressId,
  parseDeptProgressPayload,
  deptFormationText,
  deptFormationNoticeKey,
  deptFormationCapped,
  deptFormationToastId,
  deptFormationVerdict,
  deptFormationNoticeKind,
  deptFormationListSilent,
  deptFormationStalled,
  deptLiveRoles,
  deptFirstSeatPending,
  deptFirstSeatRemainingMs,
  DEPT_FORMATION_TOAST_PREFIX,
  DEPT_FIRST_SEAT_TEXT,
  type DeptFormationState,
} from "./deptprogress"; // 0.14.43 GU 「팀 직접 만들기」 대기 문구(경과·단계)·팀원 부팅 안내(순수 문구·판정 · 표시 전용) — R1F-UB: 완료 판정은 좌석 목록의 역할(deptLiveRoles·deptFormationVerdict)
import { composeFontFamily, FONT_CHOICES, ROLE_COLOR, roleDotColor } from "./appearance";
import { routeOnData } from "./mousefilter";
import { MouseTrackingFilter, MOUSE_ALL_OFF } from "./trackfilter";
import {
  shouldSuppressWheel,
  shouldSuppressWheelWin,
  WinWheelNoticeGate,
  WIN_WHEEL_NOTICE_TEXT,
  WIN_WHEEL_NOTICE_TITLE,
  wheelHandlerKind,
  macGateInputs,
  winGateInputs,
} from "./wheelgate";
import { ceoPaletteEntries } from "./selfdiag";
import { usageAskActions } from "./usageask"; // row 82: the question on his Claude usage
import { buildRepairCard, createApprovalRefresh, repairDeptLine, repairUnreadableLine, REPAIR_TOAST_TITLE, REPAIR_TOAST_BODY, type RepairBoard, type RepairCard } from "./repaircard"; // 「스스로 해결」 T5b 수리 최종 승인 카드(순수 그리기)
import {
  isMacUserAgent,
  installResultToast,
  readCliStatus,
  readInstallReport,
  readUninstallReport,
  cliButtonView,
  cliButtonIntent,
  cliNoticeLines,
  withCliNotice,
  normalizeInstallStatus,
  statusNoticePlan,
  uninstallConfirmText,
  uninstallResultToast,
  toastClassName,
  toastEmitPlan,
  INSTALL_TOAST_ID,
  UNINSTALL_TOAST_ID,
  type CliStatusView,
  type LastInstallOutcome,
  type ToastPlan,
} from "./clipath";
import {
  toastTtl,
  toastTimerPlan,
  needsExpiryBanner,
  expiryBannerText,
  pushAlarm,
  formatAlarmTime,
  type AlarmRecord,
} from "./toastttl";
import {
  permWarningToast,
  cwdBlockedNotices,
  collectCwdBlocked,
  loginItemsGuide,
  isMacFolderPermissionError,
  FT_BLOCKED_TEXT,
  type CwdBlockedEntry,
  type PrivacyTarget,
} from "./folderaccess";
// ★U6(0.14.41) 모달 층 판정 — 모달·팔레트가 떠 있는 동안 setFocus 가 xterm 에 포커스를 주지 않게 하는 가드(순수 함수 · 최상위 부수효과 0).
import { armDeferredPaneFocus, modalLayerOpen } from "./modalguard";
import { activityExpiryMs, applyDotPaint, deadReason, HIDDEN_DOT, projectActivity, RoleActivityStore } from "./roleactivity"; // ★F-01 역할 점 활동 표시(순수 판정·바뀐 것만 칠하기)
import { SurfaceListTransport, type ListArrival } from "./surfacelist"; // ★F-01 끝점별 소유 원 호출 · 응답별 독립 투영
import { sidewaysWheel, withColumnFloor } from "./panecols"; // MINCOLS: a narrow pane does not make a narrow terminal
import { beginInlineRename, inlineRenameOpen, renameBlocksRebuild } from "./inlinerename"; // ★S1 수정3 이름 바꾸기는 주인이 끝낸다(순수 판정)

declare global {
  interface Window {
    __TAURI__: {
      core: { invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> };
      event: {
        listen: (
          name: string,
          handler: (e: { payload: unknown }) => void,
        ) => Promise<() => void>;
      };
    };
  }
}
// 플랫폼 판별은 세션·페인마다 다시 할 이유가 없다 — 모듈 로드 시 1회만 읽는다(마우스 보고 필터가 소비).
const IS_WINDOWS = /Windows/i.test(navigator.userAgent);
// 셸 설치/해제 버튼은 macOS 전용(Rust install_cli_to_path 가 그 밖에서는 즉시 Err). 부정 판정
// (!IS_WINDOWS)이면 Linux가 통과해 "보이는데 안 되는 버튼" 결함이 그대로 재현되므로 양성 판정을 쓴다.
const IS_MACOS = isMacUserAgent(navigator.userAgent);
const DROP_PLATFORM = dropPlatformFromUserAgent(navigator.userAgent);

const invoke = (cmd: string, args?: Record<string, unknown>) => window.__TAURI__.core.invoke(cmd, args);
// ★복원 경로 RPC 시간 상한(2026-09-16). Tauri invoke 에도 데몬 RPC 에도 상한이 없어서, 먹통(accept 후
// 무응답) 데몬 **하나**가 start() 의 복원 체인을 영구히 붙잡으면 **탭이 하나도 렌더되지 않는다**(실측
// 재현: 부서 데몬 1개 무응답 → 화면 전체 백지). 상한을 두면 타임아웃이 기존 catch 로 떨어져
// `ok:false` 경로를 타므로 그 워크스페이스는 **보존**된다(일시 미가동으로 탭을 지우지 않는다는 기존 계약 유지).
// ⚠상한은 넉넉히 잡는다 — 재부팅 직후 Defender 스캔·디스크 캐시 콜드인 기계에서 짧은 상한은
// '살아있는 데몬을 죽었다고 오판'해 불필요한 재기동(중복 launch)을 부른다. 목적은 '빠른 포기'가 아니라
// '무한 대기 금지' 하나다.
// ⚠인자는 **부작용 없는 `invoke(...)` 하나여야 한다.** Promise.race 는 진 promise 를 취소하지
// 못하므로, 부작용 함수(예: newSurface — create_surface 뒤 makePane 으로 panes 맵에 등록)를 통째로
// 감싸면 타임아웃 뒤 그 부작용이 **뒤늦게 완주**해 화면 밖 고아 런타임을 남긴다. 그 런타임은
// `panes.has` 게이트로 같은 세션의 재입양을 영구 차단한다(이번 라운드가 없앤 결함의 재발 경로).
// ★타이머는 반드시 회수한다(finally) — 회수하지 않으면 3초 틱이 소켓마다 매번 타이머를 쌓아
// 앱이 도는 내내 만료 대기 타이머가 상주한다(누수·불필요한 웨이크업). 승자가 누구든 정리한다.
// ★상한 값은 리터럴로 흩뿌리지 않는다 — 값마다 '넘기면 무엇이 일어나는가'를 적는다(이 저장소 관례).
// winScaled: 재부팅 직후 Windows 는 Defender 스캔·콜드 디스크·ConPTY 기동이 겹쳐 같은 일이 더 걸린다.
// 맥 기준값을 그대로 쓰면 '살아 있는 데몬을 죽었다'고 오판하기 쉬우므로 그 축에서만 2배로 연다.
const winScaled = (ms: number): number => scaleForPlatform(ms, IS_WINDOWS);
const T_REG = winScaled(8_000); //  넘기면: 레지스트리 미조회 — 등재 부서 탭 보장이 이번 기동엔 안 걸린다(다음 기동 재시도)
const T_LIST = winScaled(8_000); // 넘기면: 그 소켓은 ok:false — 탭은 보존되고 이번 회차 입양만 건너뛴다
const T_STATUS = winScaled(10_000); // 넘기면: 생존 '판정 불가' — ★재기동하지 않고 보존한다(중복 launch 폭주 차단)
const T_LAUNCH = winScaled(60_000); // 넘기면: 그 부서는 이번 기동에 확보 실패 — 빈 탭 보존·다음 기동 재시도
const T_NEW = winScaled(15_000); //  넘기면: 그 탭은 빈 채로 남고 3초 틱·다음 기동이 받는다
// ★F3(2026-09-17 8라운드): 부서 데몬 종료(`cys-dept down`) 상한. 넘기면 **종료 미확인**이므로 탭을 지우지
// 않는다 — 탭이 곧 재시도 손잡이다(다음 기동의 복원 정리가 같은 부서를 다시 본다).
const T_STOP = winScaled(20_000);
// ★호출당 상한만으로는 부족하다 — 복원 체인은 **직렬**이라 부서가 여럿이면 상한의 합만큼
// 화면이 비어 있다(Windows 2배까지 겹치면 십수 분). 총량 데드라인을 넘기면 그 시점 상태로
// 즉시 화면을 세우고 나머지는 3초 틱에 맡긴다 — '늦게라도 전부'보다 '지금 보이고 곧 채워짐'이 낫다.
const START_BUDGET = winScaled(45_000);
// ★U2(0.14.41): 주인이 아직 안 온 역할 칸(구멍)을 '복원을 기다리는 중'으로 보여 주는 기한(맥 240s · Windows 480s).
// 실측 스폰 구간 90s(rc124)에 cysd 재시도 60s·1회 재스폰 90s 를 더한 값을 덮는다. 넘기면 **화면에서만** 접는다.
const ROLE_SLOT_GRACE = winScaled(ROLE_SLOT_GRACE_MS);

// ★F-01: `own` = 원 호출(pr)을 끝날 때까지 붙잡을 호출자 훅(선택). 경주에서 진 원 호출은 취소되지 않으므로, 소유 가드는 그것의
//   **실제 종료**를 봐야 한다(기동 list_surfaces → 첫 주기 디스패치 인계 · surfacelist.ts adoptStartup). 훅 실패는 호출을 막지 않는다.
const rpcT = <T,>(pr: Promise<T>, ms: number, own?: (original: Promise<T>) => void): Promise<T> => {
  try {
    own?.(pr);
  } catch {
    /* 소유 기록 실패는 호출을 막지 않는다 */
  }
  let t: ReturnType<typeof setTimeout> | undefined;
  return Promise.race([
    pr,
    new Promise<T>((_, rej) => {
      t = setTimeout(() => rej(new Error("rpc timeout")), ms);
    }),
  ]).finally(() => {
    if (t !== undefined) clearTimeout(t);
  });
};
const listen = (name: string, handler: (e: { payload: unknown }) => void) =>
  window.__TAURI__.event.listen(name, handler);

// ---------- layout model (v2: multiple workspaces, splits with ratio) ----------

// ★U2(0.14.41): pane 노드에 선택 필드 `role`(이 칸의 마지막 관측 역할 = 자리 기억 키)이 붙는다.
//   sid 가 **음수**인 pane = 구멍(주인이 아직 안 온 기억 칸 · seatlayout.ts 머리말). 구버전 앱은 음수 sid 를
//   죽은 sid 로 보고 버리므로 저장본은 하위 호환이다. 정의처는 seatlayout.ts(LNode) 하나다.
type Node = LNode;

interface Workspace {
  id: number;
  name: string;
  tree: Node | null;
  // 멀티마스터 F4: 이 workspace가 붙은 부서 데몬 소켓(undefined=기본 데몬). 한 ws의 모든 pane은 같은 socket.
  socket?: string;
  // 부서 런칭 중 임시 placeholder 표식 — 무거운 launch await 동안 탭을 즉시 표시(체감 지연 0)하기 위함.
  // launch 완료 시 false로 내리고, 실패 시 ws 자체를 제거한다. 직렬화 제외(normalizeWorkspaces)로 디스크/복원 누수 차단.
  pending?: boolean;
  // 06: 소속 그룹 id(undefined=ungrouped). 부서 ws도 그룹에 들어가면 set. 진실원=localStorage(cys-layout-v2).
  groupId?: number;
  // ★P17 seat tab: a Codex seat (agent === "codex") is not in the shared split; it has this tab, which is the whole terminal area (one pane, no group).
  //   Owner of a socket = its ORDINARY tabs only; a seat tab is never an owner. Saved with the tab; never dropped by the normalizer.
  seat?: boolean;
  // 이 탭을 사람이 만든 것이 아니라 **복원이 레지스트리를 보고 자동 생성**했는가.
  // ★회차 팬아웃 상한의 면제 판정에 쓴다. '저장본에 있었나'로 판정하면 안 된다 —
  // 자동 생성된 탭도 곧바로 저장본에 기록되므로 다음 기동엔 전부 면제되어 상한이 1회짜리가 된다.
  // pane 이 한 번이라도 붙거나 사용자가 직접 켜면 지운다(그 시점부터 '쓰는 탭'이다).
  autoCreated?: boolean;
  // ★G4(2026-09-17 10라운드 · opus 9R minor): **삭제 중**(stop 을 기다리는 창). F3 이 splice 를 stop 뒤로
  // 미루면서 삭제 중인 탭이 최대 T_STOP(그룹 삭제는 N×T_STOP) 동안 `workspaces` 에 남는다 — 그 사이 3초
  // 입양 틱이 죽어 가는 부서의 잔여 role surface 를 그 탭에 입양하면(가드가 `!w.pending` 뿐이었다) 탭이
  // splice 된 뒤 pane 런타임만 남아 누수된다. 이 축으로 입양을 막고 탭에 진행 표시(aria-busy)를 건다.
  // 런타임 전용 — 직렬화 제외(saveLayout)라 디스크·복원에 새지 않는다.
  deleting?: true;
  // ★G5(2026-09-17 10라운드 · codex 5차 ⑤): 삭제는 했으나 **데몬 종료가 실패**해 남겨 둔 탭.
  // idle 패널의 안내를 실제 동작('다시 닫아 재시도 / 지금 켜면 삭제 취소')으로 바꾸는 데만 쓴다.
  // 런타임 전용 — 다음 기동의 복원 루프는 묘비로 판정하므로 이 표식을 저장할 이유가 없다.
  stopFailed?: true;
  // ★U3(0.14.41): 사용자가 이 탭의 배치를 손댔다(분할선 3px 이상 드래그 · pane 드래그 이동). 참이면 자동 배치가
  //   **비율 리셋·재배치를 하지 않는다**(새 좌석은 그래도 대표 칸 밖으로 가서 대표 폭은 줄지 않는다). `정렬` 이
  //   끈다. undefined = 구버전 저장본(기동 때 looksManual 로 1회 추정해 boolean 으로 이관). 저장된다.
  layoutManual?: boolean;
  // ★S1 수정3(판정 02): 주인이 「이름 변경」으로 직접 정한 이름인가. 참이면 기동 복원(start 의 이름 회복)이 이 이름을
  //   자리표시로 보지 않는다 — `dept-9`·`…`·`non title`·`ws 3` 처럼 자리표시와 모양이 같은 이름도 그대로 지킨다.
  //   없으면(이 판 이전의 모든 저장본) 종전 추정 그대로다. **저장된다** — saveLayout 의 런타임 표식 털기에 넣지 마라
  //   (inlinerename.test.ts 가 저장본에 남는지 실물 saveLayout 으로 못박는다).
  nameByUser?: boolean;
  // ★U2(0.14.41): 이 탭 트리의 sid 가 속한 데몬 세대(`started_at-pid`). 기동 때 지금 세대와 다르면 옛 sid 는
  //   살아 보여도 전부 죽은 것으로 보고 **역할로만** 결속한다(sid 재사용 방어). undefined = 모름. 저장된다.
  daemonEpoch?: string;
  // ★0.14.43(GU) 「팀 직접 만들기」 대기 문구·팀원 부팅 안내용 **표시 전용** 필드 — 어떤 명령도 보내지 않고 판정에도 쓰지 않는다.
  //   런타임 전용: saveLayout 이 직렬화에서만 턴다(저장되면 다음 기동이 옛 안내를 되살린다).
  pendingSince?: number; // 대기 탭(pending)을 만든 시각(ms) — 대기 문구의 경과 시간
  pendingStage?: string; // 팩이 마지막으로 알린 단계 키(dept-create-progress) — 대기 문구의 '지금: …' 줄. undefined = 표지를 한 번도 못 받았다(구 팩·스트리밍 끔)
  pendingSpawned?: boolean; // ★R1F-UB(S4 m4): 이 호출이 데몬을 띄웠다는 `spawn` 단계 표지를 받았다 — 새 팀 표지(createdAt)를 세울지 가르는 근거(기존 팀을 돌려받은 호출엔 없다)
  createdAt?: number; // 이 세션에서 **새로 만든**(이 호출이 데몬을 띄운) 팀의 생성 성공 시각(ms) — 멱등 합류·취소·실패 분기와 기존 팀을 돌려받은 호출에는 세우지 않는다
  formationDone?: boolean; // 팀원 부팅 안내를 더 갱신하지 않는다 — 자리 판정이 끝났다(다섯 다 붙음 「모두 붙었습니다」 또는 15분 상한 「15분 경과」). 이 값은 checkDeptFormationNotices 의 자리 판정 분기 한 곳에서만 선다 — 닫힌 탭은 이 표식이 아니라 탭이 목록에서 사라져 점검 대상에서 빠진다
  // 마지막으로 낸 팀원 부팅 안내 — 열쇠(key)가 바뀔 때만 다시 낸다. muted = 사용자가 안내를 **× 버튼으로** 닫았다(noteToastClosedByUser 만 세운다 — 수명 만료·탭 닫힘은 닫음이 아니다).
  //   주기 갱신만 멈춘다 · 자리 판정의 최종 안내(모두 붙음·15분 경과·팀 데몬 무응답)는 그래도 한 번 낸다.
  formationView?: { state: DeptFormationState; key: string; muted?: boolean };
}

// 06: 워크스페이스 그룹 메타데이터. 진실원=localStorage(cys-layout-v2). 데몬은 모름(그룹=UI/solution 층).
// 부서(데몬)도 일반 그룹과 동일 구조로 표현 — anchorSocket이 있으면 부서 그룹(읽기전용 표식·teardown은 ws close가 담당).
interface GroupMeta {
  id: number;
  name: string;
  collapsed: boolean;
  pinned: boolean;
  color?: string; // hex(미지정 시 id 기반 WS_COLORS 폴백)
  anchorSocket?: string; // 부서 그룹이면 부서 데몬 socket
}

const LAYOUT_KEY = "cys-layout-v2";
// ★저장본을 **실제로 읽은 뒤에만** 영속화를 허용하는 1비트 게이트(2026-09-16 성찰 2회 · blocker).
// `workspaces` 의 모듈 초기값은 `[]` 이고 저장본은 start() 안쪽에서야 로드된다. 그 전에 무슨
// 이유로든 render()→saveLayout() 이 돌면, 사용자의 **모든 탭·그룹·분할·이름이 빈 값으로 덮인다**
// (LAYOUT_KEY 는 단일 키라 백업이 없다). 재부팅 후 배치 소실을 고치러 온 판이 같은 배치를 지우는
// 경로를 열면 안 된다. 특히 start() 실패 복구 경로가 그 위험을 새로 만들었다.
// 실패 방향: 이 값이 false 로 잘못 남으면 그 세션의 배치가 저장되지 않는다(다음 기동에 옛 배치).
//           true 로 잘못 서면 빈 배치가 사용자 배치를 파괴한다 — 후자가 비가역이므로 닫는 쪽이 기본.
let layoutLoaded = false;
// ★S1 수정1(오너 2026-11-22 「CSO 는 리뷰어 컬럼 맨 아래」): 이 저장본의 **수동 탭**에 「CSO 를 대표 칸에서 리뷰어 열로」
//   1회 이관을 이미 했는가. 저장본 루트의 `csoSide: 1` 로 남는다(saveLayout). 표식이 없는 저장본(이 판 이전)은 기동 S5 가
//   한 번 옮기고 참으로 세운다 — 그 뒤 주인이 CSO 를 다시 끌어 옮긴 수동 탭을 다음 기동이 되돌리지 않게 하려는 것이다.
//   자동(비수동) 탭은 이 표식과 무관하게 매 기동 표준 모양으로 선다(anchorHeadSafe).
//   실패 방향: false 로 잘못 남으면 수동 탭의 CSO 가 다음 기동에 한 번 더 옮겨진다(주인의 재배치 1회 무시).
//             true 로 잘못 서면 구버전 수동 탭이 옛 모양으로 남는다(`정렬` 로 복구 가능).
let csoSideDone = false;

// pane 식별 복합키 — 서로 다른 데몬이 같은 surface_id를 독립 발급하므로 (socket, sid)로 구분한다.
const paneKey = (sid: number, socket?: string): string => `${socket ?? ""}#${sid}`;

// ★U2(0.14.41): 구멍(음수 sid 기억 칸)의 보류 기한(ms) — 키 = paneKey(구멍 sid, socket). **런타임 전용**이다
// (저장하지 않는다 — 재기동하면 기동 복원이 데몬 나이로 다시 판정한다). 기한 안의 구멍은 스피너·손잡이로 보이고,
// 지나면 화면에서만 접힌다(트리의 기억은 남는다).
const holeUntil = new Map<string, number>();
const holeShownFor =
  (socket?: string) =>
  (h: number): boolean =>
    (holeUntil.get(paneKey(h, socket)) ?? 0) > Date.now();
/** plain 셸(역할 없음) 배치용 역할 맵 — 새 sid 는 null, 나머지는 '모름'(칸의 역할 기억으로 대표를 알아본다). */
const bareSeat =
  (sid: number): RoleOf =>
  (x) =>
    x === sid ? null : undefined;

// ★F3(0.14.41 · 리뷰1 minor): 사용자·전출이 **의도적으로** 닫는 sid — close_surface RPC 의 await 가
// 끝나기 전에 데몬의 PTY reader(자식이 먼저 죽는 경로)가 surface.exited 를 먼저 밀어 넣을 수 있다.
// 그 창에서 removeDeadPane 이 역할 칸을 구멍으로 보류하면, RPC 가 끝난 뒤의 로컬 정리(replaceNode)는
// 이미 구멍(음수 sid)이 된 자리를 못 찾아 아무 일도 하지 않는다 — 사용자가 닫은 칸이 "복원을 기다리는
// 중" 스피너로 최대 240/480s 남는다. invoke 직전에 표시해 두고, 그 사이의 exited 는 종전(closed)대로
// 뗀다. 정리 누락에 대비한 안전망(15s)도 둔다 — 영구히 남아 새 surface 의 보류를 오판하지 않게.
const closingSids = new Map<string, object>();
function markClosing(sid: number, socket?: string): () => void {
  const k = paneKey(sid, socket);
  const attempt = {};
  closingSids.set(k, attempt);
  const release = () => {
    if (closingSids.get(k) === attempt) closingSids.delete(k);
  };
  const timer = setTimeout(release, 15000);
  return () => { clearTimeout(timer); release(); };
}
function isClosingSid(sid: number, socket?: string): boolean {
  return closingSids.has(paneKey(sid, socket));
}

/** Tauri accepts only confirmed close or exact not_found. Cleanup stays bound to
 * this socket/SID even if the user switches workspace or focus during the await. */
async function closePane(sid: number, socket?: string): Promise<void> {
  const release = markClosing(sid, socket);
  try {
    await invoke("close_surface", { socket, surfaceId: sid });
    detachPane(sid, socket);
  } finally {
    release();
  }
}

interface PaneRuntime {
  sid: number;
  socket?: string;
  el: HTMLElement;
  termHost: HTMLElement;
  roleEl: HTMLElement; // 제목 앞 역할 신호 점 — 역할색 + 활동 표지(★F-01: 작업 중으로 관측될 때만 깜박임 · paintRoleDot 단일 렌더러)
  titleEl: HTMLElement;
  usageEl: HTMLElement;
  term: Terminal;
  fit: FitAddon;
  sentSize?: string; // MINCOLS: rows x columns last sent to resize_surface
  unlisten: (() => void)[];
  observer: ResizeObserver;
  // 바닥 고정 재적용 — 리사이즈(fitPane) 뒤 뷰포트가 바닥에서 밀려나면 복귀시킨다.
  snapToBottom: () => void;
  // ★B-230(0.14.52 · U) 읽던 줄 보존 — fitPane 이 폭을 바꾸는 리플로우를 이 안에서 일으킨다(위를 읽는 중일 때만 작동).
  keepReadingLine: (change: () => void) => void;
  // 마지막 PTY 출력 시각(ms) — 경로 주입의 스트리밍 가드(ftdrop.isStreaming)가 읽는다.
  lastOutputAt: () => number;
  // IME 조합 pending 여부 — 조합 중 주입의 순서 역전(자모 뒤섞임) 차단.
  imeBusy: () => boolean;
  // 마우스 트래킹 정합기(스펙 D4) — agent.exited 리셋 훅이 세대 캡처·장부 소거에 쓴다.
  trackFilter: MouseTrackingFilter;
}

// ---------- T5 사용량 관측 배지 (pane 헤더) ----------

interface RateWindow {
  label: string;
  used_pct: number;
  resets_at: number | null;
}
interface ObservedUsage {
  agent: string;
  ctx_tokens: number | null;
  ctx_window: number | null;
  ctx_pct: number | null;
  rate: RateWindow[];
  source: string;
  session_file: string;
  updated_at: number;
}

const sevClass = (pct: number, warn: number, crit: number): string =>
  pct >= crit ? "crit" : pct >= warn ? "warn" : "";

// 컨텍스트는 60%(/clear 사이클 임계)·80%, rate limit은 70%·90%에서 단계 상승
function renderUsage(el: HTMLElement, u: ObservedUsage | null | undefined) {
  el.replaceChildren();
  if (!u) {
    el.title = "";
    return;
  }
  const parts: { text: string; cls: string }[] = [];
  // ★D1-R2(C-30): 실측값이 없는 좌석의 CTX 가 **조용히 사라지던** 자리다. 규칙은 ctxrender 한 벌이고
  //   여기서는 그 결과를 그린다 — 값이 있으면 종전과 같은 임계 색(sevClass 동치), 없으면 중립 `CTX —`.
  const ctxPart = badgeCtxPart(u);
  let ctxTip: string | null = null;
  if (ctxPart) {
    parts.push({ text: ctxPart.text, cls: ctxPart.cls });
    ctxTip = ctxPart.tip;
  }
  for (const w of u.rate ?? [])
    parts.push({ text: `${w.label} ${Math.round(w.used_pct)}%`, cls: sevClass(w.used_pct, 70, 90) });
  if (!parts.length) {
    el.title = "";
    return;
  }
  parts.forEach((p, i) => {
    const s = document.createElement("span");
    s.textContent = (i ? "·" : "") + p.text;
    if (p.cls) s.className = p.cls;
    el.appendChild(s);
  });
  const tip: string[] = [`${u.agent} 사용량 (관측: ${u.source})`];
  if (ctxTip) tip.push(ctxTip);
  if (u.ctx_tokens != null && u.ctx_window != null)
    tip.push(`context ${u.ctx_tokens.toLocaleString()} / ${u.ctx_window.toLocaleString()} tokens`);
  for (const w of u.rate ?? []) {
    const reset = w.resets_at ? ` — reset ${new Date(w.resets_at * 1000).toLocaleString()}` : "";
    tip.push(`rate ${w.label}: ${w.used_pct}%${reset}`);
  }
  const age = Math.max(0, Math.round(Date.now() / 1000 - u.updated_at));
  if (age > 120) tip.push(`⚠ ${Math.round(age / 60)}분 전 관측 (stale)`);
  el.title = tip.join("\n");
  el.classList.toggle("stale", age > 120);
}

// ---------- T6 Control Center (전용 풀 패널 — 네이티브 실시간 모니터링) ----------
let ccOpen = false;
// E6 경보 조회 연속 실패 계수기(★0.14.41 U4-A5② · 리뷰1 #1) — 계수·리셋·'조회 불가' 판정은 probefail.ts 한 벌.
//   CC stale 배너의 ccFailStreak(대시보드 전용)와 별개 축이다. setCcOpen 보다 위에 둔다(첫 호출 전 초기화).
const alertsTracker = makeAlertsTracker();
let ccTimer: number | null = null;
let ccHwTimer: number | null = null;
let ccClockTimer: number | null = null;
let ccUptimeBase = 0;
let ccUptimeFetchedAt = 0;
type CcTab =
  | "live" | "eff" | "skills" | "sessions" | "weekly" | "learn"
  | "board" | "tasks" | "feed" | "alarms" | "trash" | "office";
let ccTab: CcTab = "office";
let ccEffWindow = "today";
let ccSkillsWindow = "today";
let ccSessionsWindow = "7d";
let ccSessionsStarOnly = false;
let ccSessionsRedact = false;
let ccSessionSelected: string | null = null;
// 계정 Rate Limit(전 조직 병합 뷰) — usage_accounts_all 최신 스냅샷. Live KPI/게이지가 이 데이터를 폴백보다 우선.
let ccAccounts: any[] = [];
// 계정 라벨(이메일) 가림 토글 — 스크린샷 공유용. 결정론 해시 6자로 치환.
let ccAcctRedact = localStorage.getItem("cys-cc-acct-redact") === "1";
// ★0.14.43 뷰어별 숨김 계정(키 = provider:account_id) — 사이드바 사용량 패널과 Control Center Live(KPI·계정 표)가 공유한다. 저장소는 main.ts 만
// 만진다(usagebar.ts 는 순수 — 값 검증 sanitizeHiddenKeys 만 거기 있다). 읽기·쓰기 전부 try/catch — 저장소 차단·깨진 JSON 이어도 패널은 숨김 없음으로 정상.
const USAGE_HIDDEN_KEY = "cys-usage-hidden";
let usageHidden: Set<string> = new Set();
try {
  usageHidden = sanitizeHiddenKeys(JSON.parse(localStorage.getItem(USAGE_HIDDEN_KEY) || "[]"));
} catch {
  /* 저장소 차단·깨진 JSON — 숨김 없음으로 시작 */
}
/** 계정 하나의 숨김을 뒤집고 저장한다(최대 USAGE_HIDDEN_MAX). 저장이 막혀도 이번 실행 동안은 유지된다. */
function toggleUsageAcctHidden(key: string): void {
  if (!key) return;
  if (usageHidden.has(key)) usageHidden.delete(key);
  else if (usageHidden.size < USAGE_HIDDEN_MAX) usageHidden.add(key);
  try {
    localStorage.setItem(USAGE_HIDDEN_KEY, JSON.stringify([...usageHidden]));
  } catch {
    /* 저장소 차단 — 이번 실행 동안만 유지 */
  }
}
// 스킬 보드 카탈로그 캐시 + 검색어 — 검색은 재fetch 없이 renderBoardDomains 재렌더(깜빡임 방지).
let ccBoardCatalog: any = { domains: [], actions: [] };
let ccBoardSearch = "";
// 보드 버튼 호출수 뱃지(B2) — control_skills 7d by_skill 캐시(스킬명→호출수).
let ccBoardCalls: Record<string, number> = {};

// HUD-5: 밀도 모드 — 비기술자 Glance(오늘 큰 글씨) ↔ 엔지니어 Ops(6탭). body class 1개가 진실원.
type CcDensity = "ops" | "glance";
let ccDensity: CcDensity =
  (localStorage.getItem("cys-cc-density") as CcDensity) === "glance" ? "glance" : "ops";
// Tasks Control Center: Glance 모드 안에서 보여줄 면(Live=시스템부하 ↔ tasks=부서 업무) — 오너 선택.
let ccGlanceFace: "live" | "tasks" =
  localStorage.getItem("cys-cc-glance-face") === "tasks" ? "tasks" : "live";
// 마지막 org_fleet 스냅샷 — 실시간 이벤트(task.changed/status.changed)가 셀 단위로 패치한다.
let lastFleet: any = null;
/** seen = a look has written it; seq = the order of its last write (a look's or the restart's): an answer asked before it writes nothing (F4 method 5); at = when its last look was claimed. */
type DeptLook = { seen: boolean; seq: number; at: number; facts: DeptFacts; silence: Silence; notice: string[]; result?: string };
const deptLooks = new Map<string, DeptLook>();
/** next = one counter for every request and every write of a restart, taken before the call; fleet = the newest list answer applied (A4578 S7 F4 method 5). identOf: a
 *  daemon's identity from its system.identify answer; a failed call is none. R4 (R4-DESIGN-706.md): busy = a press runs, from its click to its result, and the list
 *  waits (O3); note = the sentence of a press whose department left the list, drawn once above it. */
const deptOrder = { next: 0, fleet: 0, busy: false, note: "" };
const identOf = (id: any): Ident | null => (!id || id.fail ? null : { pid: id.daemon_pid ?? undefined, started: id.started_at ?? undefined });
const askDept = (cmd: string, socket: string): Promise<any> => // 2 s: a daemon that never answers must not hold the row; a failure is { fail } (F4e)
  Promise.race([invoke(cmd, { socket }).catch((e) => ({ fail: failKind(String(e)) })), new Promise((r) => setTimeout(() => r({ fail: "silent" }), 2000))]);

const CC_ROLE_COLOR = ROLE_COLOR; // 역할색 단일 출처 = appearance.ts (pane 역할 점과 공유)
const CC_STATE: Record<string, { cls: string; label: string }> = {
  working: { cls: "working", label: "작업중" }, idle: { cls: "idle", label: "대기" },
  error: { cls: "error", label: "오류" }, offline: { cls: "offline", label: "오프라인" },
};
const ccEsc = (s: string) =>
  s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

// ★D2-R2(C-30) — Tasks 막대의 "값 없음" 칸 한 벌. 값/문면은 ctxrender(순수·시험 대상)에서 오고,
//   여기서는 HTML 로만 감싼다. 두 상태를 섞지 않는다: stale=`?` · none=`—`.
function ctxBarNoValueHtml(src: "stale" | "none"): string {
  const nv = barCtxNoValue(src);
  return (
    `<span class="cc-tbar" style="max-width:130px" title="${ccEsc(nv.title)}">` +
    `<span class="cc-tbar-track"><span class="cc-tbar-fill" style="width:0%"></span></span>` +
    `<span class="cc-tbar-pct" style="color:#94a3b8">${ccEsc(nv.value)}</span></span>`
  );
}
const ccFmtTokens = (n: number) => (n >= 10000 ? `${(n / 10000).toFixed(1)}만` : n.toLocaleString());
// 비용: $1 미만은 4자리(소액 가시), 이상은 2자리.
const ccMoney = (v: number) => `$${v > 0 && v < 1 ? v.toFixed(4) : v.toFixed(2)}`;
const CC_TOK_SEG: [string, string, string][] = [
  ["input", "입력", "#3b82f6"], ["output", "출력", "#00e676"],
  ["cache_creation", "캐시생성", "#ffa726"], ["cache_read", "캐시읽기", "#8b5cf6"],
];

function ccUptimeStr(s: number): string {
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = s % 60;
  return [h, m, sec].map((x) => String(x).padStart(2, "0")).join(":");
}
function ccReset(label: string, epoch: number | null): string {
  if (!epoch) return "";
  const d = new Date(epoch * 1000);
  const p = (x: number) => String(x).padStart(2, "0");
  return label === "7d"
    ? `리셋 ${p(d.getMonth() + 1)}/${p(d.getDate())}`
    : `리셋 ${p(d.getHours())}:${p(d.getMinutes())}`;
}
function ccAggRate(fleet: any[]): Record<string, { used: number; reset: number | null }> {
  // ★0.14.43(UI2): 순수 집계(usagebar.ts aggSeatRates) — 경보 부적격(alert_eligible=false)·리셋 지난 창을 뺀다. 좌석 usage.rate 는 로그인을 바꾼 뒤에도
  //   옛 계정의 마지막 값(예 99%)을 리셋 전까지 들고 있어, 종전 '전 노드 최대값'이 그 값을 KPI 폴백의 대표값으로 되살렸다.
  return aggSeatRates(fleet, Date.now() / 1000);
}

// 시:분(epoch 초) — 계정 소진 예상·최근 실행 시작시각의 간단 표기.
function ccHHMM(epoch: number): string {
  if (!Number.isFinite(epoch) || epoch <= 0) return "";
  const d = new Date(epoch * 1000);
  const p = (x: number) => String(x).padStart(2, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}`;
}
// 자산 mtime(epoch 초) → YYYY.MM.DD — 자산 칩 툴팁.
function ccAssetDate(mtime: any): string {
  const n = Number(mtime);
  if (!Number.isFinite(n) || n <= 0) return "";
  const d = new Date(n * 1000);
  const p = (x: number) => String(x).padStart(2, "0");
  return `${d.getFullYear()}.${p(d.getMonth() + 1)}.${p(d.getDate())}`;
}
// 결정론 해시 6자(djb2) — 계정 라벨 가림(스크린샷용). 같은 라벨은 항상 같은 해시.
function ccHash6(s: string): string {
  let h = 5381;
  for (let i = 0; i < s.length; i++) h = ((h << 5) + h + s.charCodeAt(i)) >>> 0;
  return h.toString(16).padStart(8, "0").slice(0, 6);
}
const ccAcctLabel = (label: string): string => (ccAcctRedact ? `#${ccHash6(label)}` : label);
// 지정 rate 라벨(5h/7d)에서 사용률 최고 계정 — Live KPI/게이지의 "최고 사용 계정 기준" 값.
// ★0.14.43: 후보를 제한한다(kpiCandidates — usagebar.ts 순수 판정): 숨기지 않았고 ∧ 리셋 안 지났고 ∧ (사용 중 ∨ 관측 나이 ≤ 30분 ∧ 스냅샷 아님).
//   옛 계정의 지난 100% 가 KPI 를 빨갛게 만들지 않게 한다. 후보가 없으면 null — renderLiveBody 가 종전 '없음' 경로를 탄다
//   (계정 병합 값이 없을 때와 같다: ccAggRate 의 전 노드 최대값 폴백 → 그것도 없으면 0%·빈 부제).
function ccAcctMax(label: string): { used: number; reset: number | null; acct: string } | null {
  let best: { used: number; reset: number | null; acct: string } | null = null;
  for (const a of kpiCandidates(ccAccounts, label, Date.now() / 1000, usageHidden)) {
    for (const r of a.rate ?? []) {
      if (r.label !== label) continue;
      const used = Number(r.used_pct);
      if (!Number.isFinite(used)) continue;
      if (!best || used > best.used)
        best = { used, reset: r.resets_at ?? null, acct: String(a.label ?? a.account_id ?? "?") };
    }
  }
  return best;
}

// 계정 Rate Limit 섹션 — 전 조직 병합 계정을 provider·라벨·plan·5h/7d 게이지·리셋·관측 뱃지로 렌더.
// ★0.14.43: 별명(alias)·'● 사용 중'·'이전 로그인'·'오래됨' 배지 · 게이지는 사이드바와 같은 windowView 규칙(리셋 지남 → 폭 0·'리셋됨'·경고색 없음) ·
//   오래된 관측(30분 초과·스냅샷)과 숨긴 계정은 흐리게 · 행마다 숨기기/보이기 단추(뷰어별 — 사이드바와 같은 저장소 · 클릭은 호스트 위임 리스너).
function renderAccounts() {
  const host = document.getElementById("cc-accounts");
  if (!host) return;
  if (!ccAccounts.length) {
    host.innerHTML = `<div class="cc-empty">관측된 계정 없음</div>`;
    return;
  }
  const nowSec = Date.now() / 1000;
  host.innerHTML = ccAccounts
    .map((a) => {
      const prov = ccEsc(String(a.provider ?? "?"));
      const who = ccEsc(ccAcctLabel(String(a.label ?? a.account_id ?? "?"))); // 이메일(🔒 가림 거침) 또는 account_id
      const alias = acctAlias(a);
      const label = alias ? `${ccEsc(alias)} (${who})` : who; // 별명이 있으면 `별명 (이메일/해시)`
      const key = acctKey(a);
      const hiddenNow = usageHidden.has(key);
      const old = isOldObservation(a, nowSec);
      const plan = a.plan ? `<span class="cc-acct-plan">${ccEsc(String(a.plan))}</span>` : "";
      // 게이지 — windowView 규칙(사이드바와 같다): 리셋 지남 → 폭 0·'리셋됨'·경고색 없음 · 값 없음 → '—' · 임계 70/90 은 windowView 가 판정. cc-tbar 재사용.
      const gauges = ["5h", "7d"]
        .map((lab) => {
          const v = windowView(a, lab, nowSec);
          const fill = v.state === "ok" ? `<span class="cc-tbar-fill ${v.sev}" style="width:${v.pct ?? 0}%"></span>` : "";
          return `<div class="cc-tbar"><span class="cc-tbar-lab">${lab}</span><span class="cc-tbar-track">${fill}</span><span class="cc-tbar-pct">${ccEsc(v.text)}</span><span class="cc-tbar-reset">${ccEsc(v.resetText)}</span></div>`;
        })
        .join("");
      const badges: string[] = [];
      if (a.in_use === true) badges.push(`<span class="cc-acct-badge on">● 사용 중</span>`);
      if (isPreviousLogin(a)) badges.push(`<span class="cc-acct-badge">이전 로그인</span>`); // claude · 지금 로그인된 폴더가 없고(빈 배열) 사용 중이 아닐 때만 — 판정은 순수 isPreviousLogin 하나(R1F-UB S2 m-1 ⓑ)
      if (a.updated_at == null) badges.push(`<span class="cc-acct-badge">관측 전</span>`);
      // 0.14.42: 관측 경로 고장(예: agy_http_401)은 '관측 전'과 구별해 코드째 보인다(사이드바와 같은 source_error).
      if (typeof a.source_error === "string" && a.source_error)
        badges.push(`<span class="cc-acct-badge warn">관측 실패 ${ccEsc(a.source_error)}</span>`);
      if (a.adapter === false) badges.push(`<span class="cc-acct-badge">관측 어댑터 없음</span>`);
      if (old) badges.push(`<span class="cc-acct-badge">오래됨</span>`); // 관측 나이 > 30분 또는 스냅샷 — 행 전체도 흐리게
      const stale = Number(a.stale_secs);
      if (Number.isFinite(stale) && stale > 120) badges.push(`<span class="cc-acct-badge">${Math.round(stale / 60)}분 전 관측</span>`);
      if (a.exhaust_at != null) badges.push(`<span class="cc-acct-badge warn">이 속도면 ${ccHHMM(Number(a.exhaust_at))} 소진</span>`);
      // ★R1F-UB(S2 m-4): 문구를 사실대로 — 숨기면 KPI 의 **계정 후보**에서 빠지고, 후보가 하나도 남지 않으면 KPI 는 전 좌석 값으로 표시된다(숨김을 모르는 좌석 집계 · 동작은 종전 그대로).
      const hideTip = hiddenNow
        ? "사이드바 사용량 패널과 위 KPI 에 이 계정을 다시 넣습니다"
        : "사이드바 사용량 패널과 위 KPI 의 계정 후보에서 이 계정을 뺍니다(계정 후보가 하나도 남지 않으면 KPI 는 좌석 값으로 표시됩니다)";
      const hideBtn = `<button type="button" class="cc-acct-hide" data-acct-key="${ccEsc(key)}" title="${hideTip}">${hiddenNow ? "보이기" : "숨기기"}</button>`;
      return `<div class="cc-acct-row${old || hiddenNow ? " dim" : ""}"><span class="cc-acct-prov">[${prov}]</span><span class="cc-acct-label">${label}</span>${plan}<div class="cc-acct-gauges">${gauges}</div><span class="cc-acct-badges">${badges.join("")}</span>${hideBtn}</div>`;
    })
    .join("");
}

// HUD-5: 밀도 전환 — 순수 CSS(body class)가 진실원. JS는 class 토글 + 영속 + 버튼 라벨만.
function applyCcDensity(mode: CcDensity) {
  ccDensity = mode;
  document.body.classList.toggle("cc-glance", mode === "glance");
  localStorage.setItem("cys-cc-density", mode);
  const b = document.getElementById("btn-cc-density");
  if (b) b.textContent = mode === "glance" ? "🔍 상세보기" : "👁 한눈에";
  // Glance는 단일 면 — 오너 선택(Live=시스템부하 ↔ tasks=부서 업무)으로 전환. 분석 전용 탭이면 그 면으로.
  if (mode === "glance") applyGlanceFace(ccGlanceFace);
}

// Glance 면 토글(오너: Live↔작업, 선택된 면을 크게). 토글 버튼은 Glance에서만 보인다(CSS).
function applyGlanceFace(face: "live" | "tasks") {
  ccGlanceFace = face;
  localStorage.setItem("cys-cc-glance-face", face);
  const fb = document.getElementById("btn-cc-glance-face");
  if (fb) fb.textContent = face === "tasks" ? "📊 Live" : "📋 작업";
  if (ccDensity === "glance") setCcTab(face);
}

// ── 셸 cys 설치/해제 버튼(macOS 전용) ─────────────────
// 버튼 하나가 상태 2종을 겸한다(미설치=설치 / 설치됨=해제). 라벨·툴팁·클릭 분기의 진실은 이 모듈
// 변수 하나이고, 판정은 clipath.ts 순수 함수가 한다(main.ts는 배선만 — clipath.test.ts가 잠근다).
//
// ★(BLOCK-1(d)) cli_install_status 의 notes 를 **반드시 사용자에게 보여준다**. Rust 는 "이 자리에
// 남의 실체 파일이 있다"를 이미 탐지해 문장으로 보내는데, 예전 TS 타입에는 notes 필드 자체가 없어
// 한 글자도 노출되지 않았다 — 사용자는 버튼을 누르는 순간 자기 파일이 어떻게 되는지 모른 채 눌렀다.
// 노출 경로는 둘이다: ①버튼 툴팁(상주) ②CC 열 때 sticky 토스트 1회(같은 id 재호출은 갱신).
const CLI_STATUS_UNKNOWN: CliStatusView = {
  supported: true,
  button: "unknown",
  linkState: "unknown",
  notes: [],
  backups: [],
  cysLink: "",
  cysdLink: "",
};
let cliStatus: CliStatusView = { ...CLI_STATUS_UNKNOWN };

// ★(I2 · adv8) 직전 설치 시도의 결과 래치. 상태 조회는 **링크의 존재**만 보므로, 그림자화·확인
// 불가로 끝난 설치 직후에도 installed=true 를 돌려주고 버튼이 '해제'로 뒤집힌다 — 방금 "미완료"
// 라고 읽은 사용자가 같은 자리를 누르면 정반대(비가역 해제)가 나간다. 라벨은 이 둘의 합으로 정한다.
// 래치는 Control Center 를 다시 열 때와 해제 성공 직후에 풀린다(해제 경로가 영영 막히지 않게).
let cliLastInstall: LastInstallOutcome = null;

function applyCliButtonView() {
  const b = document.getElementById("btn-install-cli") as HTMLButtonElement | null;
  if (!b) return;
  // (I3①) 툴팁은 토스트와 **같은 고지 줄**을 단다 — 토스트는 60초 뒤 사라지고 툴팁은 상주하므로,
  // 남는 쪽이 덜 말하면 잔존 백업본 정보가 그대로 소실된다.
  const v = cliButtonView(cliStatus.button, cliNoticeLines(cliStatus), cliLastInstall);
  b.textContent = v.label;
  b.title = v.title;
  // platform_supported=false 는 Rust 의 명시 부정이다(macOS 아님) — 그때만 되숨긴다.
  // 판독 실패(응답 없음)로는 숨기지 않는다: 기능이 조용히 사라지는 쪽이 더 나쁘다.
  if (!cliStatus.supported) b.hidden = true;
}

// 결과 토스트 배선 — clipath.ts 가 등급(category)과 **수명(sticky)** 까지 정한다(MINOR-10).
// 경고 본문은 200자 안팎이라 volatile 8초로는 읽히지 않는다: 아직 할 일이 남은 결과만 60초 sticky.
//
// ★(MINOR-N6) volatile 로 낼 때는 같은 id 의 **살아 있는 sticky 를 먼저 내린다**. 예전엔 그러지
// 않아, 설치 실패 sticky(60초)가 떠 있는 상태에서 다시 눌러 성공하면 '⚠ 실패'와 '✅ 완료'가
// 최대 60초 나란히 공존했다 — 사용자는 둘 중 무엇이 현재 상태인지 알 수 없다.
function showCliToast(plan: ToastPlan) {
  const emit = toastEmitPlan(plan);
  if (emit.dismissStickyId) dismissToast(emit.dismissStickyId);
  if (emit.sticky) stickyToast(plan.id, plan.category, plan.title, plan.body);
  else toast(plan.category, plan.title, plan.body);
}

// ══════════════════════════════════════════════════════════════════════════════
// ★MAJOR-3(2026-08-25 8R) 상태 조회의 **동시성 가드** — 진행 중 억제 + 세대 카운터
// ══════════════════════════════════════════════════════════════════════════════
// 7R 이 Rust `cli_install_status` 를 async 로 내리면서(#[tauri::command] 는 함수의 asyncness 로
// ExecutionContext 를 정한다) IPC 핸들러의 **직렬화가 사라졌다**. 그 전에는 Blocking 컨텍스트라
// 조회가 도는 동안 다음 조회가 시작조차 못 했는데, 지금은 Control Center 를 빠르게 여닫는 만큼
// `$SHELL -lc 'which -a …'` **로그인 셸이 동시에 뜬다**(Rust probe_path_shadows: 기한 5초 +
// -lc 미지원 셸 폴백 재시도 1회 = 최대 10초/회). 7R 주석은 "새 동시성도 열리지 않는다"고 단정하며
// 근거로 '버튼 disabled' 를 들었지만, 상태 조회의 실제 호출부는 버튼이 아니라 setCcOpen 안의
// `void refreshCliInstallState()` 다 — 그 경로에는 가드가 없었다.
//
// 둘째 결함은 **last-writer-wins** 였다. `cliStatus = readCliStatus(await invoke(...))` 에 요청
// 구분이 없어, 늦게 끝난 옛 프로브가 액션 직후의 재조회 결과를 덮을 수 있다. 그러면 결과 토스트에
// 접어 넣는 고지 줄(withCliNotice)과 버튼 라벨이 **낡은 사실**로 되돌아간다 — I2 가 닫은 '라벨과
// 실제가 어긋나는 창'과 같은 계열이다.
//
// 관례는 이 파일에 이미 있다. 재진입 억제는 `boardBusy`(runSkillButton), 늦은 응답의 덮어쓰기
// 차단은 **세대 카운터**(trackFilter.generation / clearLedgerIfGeneration) 다. 그 둘을 그대로
// 쓴다 — 새 타이머·폴링은 만들지 않는다(이 코드베이스의 상시 원칙).
let cliStatusGen = 0; // 최신 요청 세대. 응답은 자기 세대가 아직 최신일 때만 상태를 쓴다.
let cliStatusBusy = false; // 프로브가 떠 있는가(= 로그인 셸이 아직 살아 있는가).

// 읽기 전용 상태 조회(관리자 승격 없음). ★폴링 금지(WINAUDIT 타이머 증식) — CC 열 때 1회 +
// 설치/해제 직후 1회뿐이다. 실패해도 기능이 죽지 않는 부수 조회라 조용히 unknown으로 두고,
// unknown의 라벨은 '설치'다(멱등한 설치 쪽 — 비가역 해제로 기울지 않는다).
//
// ★(G2 · 2026-08-25 5R) `notice` 인자: 상시 고지 토스트(cli-status-notes)를 낼 것인가.
// 설치·해제 **직후**의 재조회에서는 false 다 — 같은 사실(옮겨 둔 원본·남의 파일)이 결과 토스트에
// 이미 실려 있어서, 그대로 두면 서로 다른 문장의 sticky 가 둘 뜬다(한 사건, 두 알림). 그 경로에서는
// 호출측이 withCliNotice 로 결과 토스트 **하나**에 접어 넣는다. 정보는 줄지 않는다(툴팁에도 상주).
//
// ★(MAJOR-3) `force`: 액션(설치·해제) **직후**의 재조회인가. 이 한 갈래만 중복 억제를 건너뛴다.
async function refreshCliInstallState(opts: { notice?: boolean; force?: boolean } = {}) {
  if (!IS_MACOS) return;
  // (MAJOR-3) 진행 중이면 **새 로그인 셸을 띄우지 않는다.** 관측만 하는 재진입(CC 토글·팔레트
  // act:cc·부팅 경로)은 버려도 잃는 것이 없다 — 이미 떠 있는 프로브가 곧 같은 답을 낸다.
  // 예외는 액션 직후 재조회(force)뿐이다: 그것은 **설치·해제가 일어난 뒤의 사실**을 읽어야 하므로
  // 액션 이전에 시작된 프로브의 답으로 대신할 수 없다(버리면 라벨과 고지 줄이 낡은 채 남는다 —
  // MINOR-11 이 닫은 창의 재개방). 그래서 동시 프로브 수의 상한은 '사용자가 누른 액션 수'로 묶인다.
  if (cliStatusBusy && !opts.force) return;
  const gen = ++cliStatusGen;
  cliStatusBusy = true;
  // 응답은 **지역 변수로 받는다.** await 뒤에 곧바로 cliStatus 에 대입하면 세대 검사를 할 자리가
  // 없어져(대입이 이미 끝난 뒤다) 가드가 장식이 된다.
  let view: CliStatusView;
  try {
    view = readCliStatus(await invoke("cli_install_status"));
  } catch {
    view = { ...CLI_STATUS_UNKNOWN };
  }
  // 늦게 도착한 낡은 응답은 최신 상태를 **덮지 않는다**(last-writer-wins 차단). busy 도 최신
  // 세대만 내린다 — 옛 응답이 내리면 아직 살아 있는 프로브를 '없다'고 말하게 되어 억제가 뚫린다.
  // (프로브가 영영 돌아오지 않는 환경에서는 busy 가 남아 관측 재조회가 멎지만, 그때는 애초에 읽을
  //  수 있는 상태가 없다 — 라벨은 안전한 쪽('설치')에 머물고, 다음 액션의 force 가 그 자물쇠를 푼다.)
  if (gen !== cliStatusGen) return;
  cliStatusBusy = false;
  cliStatus = view;
  applyCliButtonView();
  if (opts.notice === false) return;
  const notice = statusNoticePlan(cliStatus); // 고지할 것(notes·잔존 백업)이 없으면 null — 정상은 무음
  if (notice) showCliToast(notice);
}

function setCcOpen(open: boolean) {
  ccOpen = open;
  document.getElementById("cc-panel")!.hidden = !open;
  if (open) {
    applyCcDensity(ccDensity); // 저장된 밀도 모드 복원(class·버튼 라벨)
    // 기본 탭(오피스) 정합: index.html 초기 hidden/active와 ccTab 상태를 열 때마다 동기화.
    // glance 밀도는 applyCcDensity→applyGlanceFace가 이미 면(live/tasks)을 강제했으므로 건드리지 않는다.
    if (ccDensity !== "glance") setCcTab(ccTab);
    // ★0.14.41(리뷰1 #7): 닫혀 있던 동안 남은 경보 실패 계수를 푼다 — 다시 연 직후의 일시 실패 1회가 옛 계수와 합산돼
    //   곧바로 '경보 조회 불가'가 뜨지 않게. 반드시 아래 refreshControlCenter() 보다 먼저.
    alertsTracker.reset();
    refreshControlCenter();
    refreshHw();
    tickCc();
    // 셸 설치 상태는 CC를 열 때 1회만 확인한다(주기 조회 없음). ★반드시 fire-and-forget —
    // 여기서 await 하면 아래 타이머 생성이 응답을 기다리며 막힌다(e2e shim의 invoke는 영구 pending).
    // (I2) 패널을 다시 여는 것은 '처음부터'의 자연스러운 경계다 — 직전 설치 래치를 여기서 푼다.
    // 그래야 '다시 설치' 표시가 그 세션의 잔상으로 끝나고, 해제 경로가 영구히 막히지 않는다.
    cliLastInstall = null;
    void refreshCliInstallState();
    if (ccTimer == null) ccTimer = setInterval(refreshControlCenter, 5000) as unknown as number;
    if (ccHwTimer == null) ccHwTimer = setInterval(refreshHw, 2000) as unknown as number;
    if (ccClockTimer == null) ccClockTimer = setInterval(tickCc, 1000) as unknown as number;
  } else {
    officeStopWatch(); // ★0.14.44 B5 패널을 닫으면 오피스 건강 확인도 멈춘다
    deptLooks.forEach((l) => { l.result = undefined; l.facts.refusal = l.facts.uncertain = undefined; }); // A4578 S7: a result stays until the list closes
    deptOrder.note = "";
    if (ccTimer != null) { clearInterval(ccTimer); ccTimer = null; }
    if (ccHwTimer != null) { clearInterval(ccHwTimer); ccHwTimer = null; }
    if (ccClockTimer != null) { clearInterval(ccClockTimer); ccClockTimer = null; }
    // 대기 렌더 상한 복원 — feedPendingExpanded 선언 주석이 '패널을 닫으면 되돌린다'고 적고
    // 있었는데 이 경로에 그 코드가 없어 **거짓 계약**이었다(성찰3 설계렌즈 minor). 재열기가
    // 리셋을 보장하지도 않는다: 재열기의 setCcTab(ccTab) 은 `ccDensity !== "glance"` 조건부라
    // glance 밀도에서는 상한이 풀린 채 돌아온다. 주석을 좁히는 대신 코드를 참으로 만든다 —
    // 패널을 닫는 것은 자연스러운 '처음부터' 경계이고, 되살리는 비용은 '더 보기' 클릭 1회다.
    feedPendingExpanded = false;
  }
}

function tickCc() {
  const p = (x: number) => String(x).padStart(2, "0");
  const clk = document.getElementById("cc-clock");
  if (clk) {
    const n = new Date();
    clk.textContent = `${n.getFullYear()}.${p(n.getMonth() + 1)}.${p(n.getDate())} ${p(n.getHours())}:${p(n.getMinutes())}:${p(n.getSeconds())}`;
  }
  const up = document.getElementById("cc-uptime-val");
  if (up && ccUptimeFetchedAt) {
    up.textContent = ccUptimeStr(ccUptimeBase + Math.floor(Date.now() / 1000 - ccUptimeFetchedAt));
  }
}

async function refreshControlCenter() {
  if (!ccOpen) return;
  // 계정 Rate Limit(전 조직 병합) — Live KPI/게이지가 이 데이터를 쓰므로 대시보드 렌더 전에 최신화.
  // ★U1: 사이드바 사용량 패널과 **같은 공유 fetcher**(refreshAccountsShared)를 쓴다. force 는 사이드바의
  //   부팅 유예·30초 간격만 건너뛰고(종전 5초 주기 보존) in-flight 가드는 지킨다 — 종전 직접 invoke 는
  //   5초마다 가드 없이 겹쳐 쌓였다(조사 §8-③). 실패는 fetcher 가 삼키고 직전 스냅샷을 유지한다.
  if (ccTab === "live") await refreshAccountsShared(true);
  try {
    renderControlCenter(await invoke("control_dashboard"));
    ccFailStreak = 0;
  } catch {
    // 데몬 일시 부재 — 다음 틱 재시도. 연속 실패는 stale 배너로 표면화(B-11).
    ccFailStreak++;
  }
  updateCcStale();
  // ★0.14.41(U4-A5②): 경보 조회 실패·미측정 응답(alerts 비배열)을 '경보 0'으로 접지 않는다 — 연속 실패를 따로 세어
  //   ALERTS_FAIL_LIMIT(3)회부터 회색 '경보 조회 불가' 배지. 그 전의 일시 실패는 직전 표시 유지(깜빡임 0).
  //   조회·계수·판정은 probefail.ts(readAlerts·alertsTracker) — 여기는 그리기만 한다(배선 핀: probefail.test).
  const alerts = await readAlerts(() => invoke("control_alerts"));
  try {
    renderAlerts(alertsTracker.step(alerts));
  } catch {
    /* graceful — 배지 DOM 부재 등 */
  }
  if (ccTab === "eff") refreshEfficiency();
  if (ccTab === "skills") refreshSkills();
  // B-7: sessions·weekly도 동일 5초 주기 — 구 구현은 탭 진입 1회 로드 후 정지였다.
  if (ccTab === "sessions") refreshSessions();
  if (ccTab === "weekly") refreshWeekly();
  if (ccTab === "learn") refreshLearn();
  // Tasks 안전망 reconcile: 이벤트 누락·부서 신규 기동을 5초 폴링으로 보정(평시는 이벤트 드리븐).
  if (ccTab === "tasks") refreshTasks();
  if (ccTab === "feed") refreshFeed();
  // ★m3: 탭 진입(setCcTab)만으로는 목록이 멈춘다 — 다른 탭과 같은 5초 주기로 다시 읽는다.
  if (ccTab === "trash") void refreshTrash();
  // 보드는 카탈로그 전체 재렌더 없이 최근 실행 카드만 5초 갱신(깜빡임 방지).
  if (ccTab === "board") refreshBoardRuns();
}

// B-11: 연속 실패 표면화 — 3틱(15초) 연속 실패면 footer를 경고로 전환(조용한 stale 오인 차단)
let ccFailStreak = 0;
function updateCcStale() {
  const f = document.getElementById("cc-footer");
  if (!f) return;
  if (ccFailStreak >= 3 && !alertsQuiet("ccFooter")) { // ★TOAST: 푸터 경고 문구는 끈다(ccFailStreak 계수·재시도는 그대로)
    f.textContent = "⚠ 데몬 응답 없음 — 표시 중인 값은 마지막 성공 시점 기준(자동 재시도 중)";
    f.classList.add("stale");
  } else {
    f.classList.remove("stale");
  }
}

// E6 경보 — 헤더 배지(개수) + Live 뷰 상단 스트립. severity: warn(주황)/crit(빨강) · ★0.14.41 unknown(회색 '조회 불가').
// 입력은 alertsTracker.step 이 낸 표시 값(판정은 probefail.ts) — 이 함수는 DOM 에 옮기기만 한다.
function renderAlerts(v: AlertsView | null) {
  if (alertsQuiet("renderAlerts")) return; // ★TOAST: 경보 배지·스트립은 그리지 않는다(데이터 AlertsView 는 그대로 흐른다 — 이 함수는 DOM 에 옮기기만 한다)
  if (!v) return; // 조회 실패가 아직 상한 미만 — 직전 표시 유지(0 으로 접지 않는다)
  const badge = document.getElementById("cc-alertbadge");
  if (badge) {
    badge.hidden = v.hidden;
    badge.textContent = v.text;
    badge.className = "cc-alert-badge " + v.cls;
    badge.title = v.title;
  }
  const strip = document.getElementById("cc-alerts");
  if (strip)
    strip.innerHTML = v.rows
      .map(
        (x) =>
          `<div class="cc-alert-row ${x.sev}"><span class="cc-alert-icon">${x.icon}</span><span class="cc-alert-msg">${ccEsc(x.msg)}</span></div>`,
      )
      .join("");
}

async function refreshEfficiency() {
  try {
    renderEfficiency(await invoke("control_analytics", { window: ccEffWindow }));
  } catch {
    /* graceful */
  }
}

async function refreshSkills() {
  try {
    renderSkills(await invoke("control_skills", { window: ccSkillsWindow }));
  } catch {
    /* graceful */
  }
}

async function refreshSessions() {
  try {
    renderSessions((await invoke("control_sessions", { window: ccSessionsWindow, redact: ccSessionsRedact })) as any);
  } catch {
    /* graceful */
  }
}

async function refreshWeekly() {
  try {
    renderWeekly((await invoke("control_weekly")) as any);
  } catch {
    /* graceful */
  }
}

function setCcTab(view: CcTab) {
  ccTab = view;
  if (view !== "tasks") deptLooks.forEach((l) => { l.result = undefined; l.facts.refusal = l.facts.uncertain = undefined; });
  if (view !== "tasks") deptOrder.note = "";
  document.getElementById("cc-view-live")!.hidden = view !== "live";
  document.getElementById("cc-view-eff")!.hidden = view !== "eff";
  document.getElementById("cc-view-skills")!.hidden = view !== "skills";
  document.getElementById("cc-view-sessions")!.hidden = view !== "sessions";
  document.getElementById("cc-view-weekly")!.hidden = view !== "weekly";
  document.getElementById("cc-view-learn")!.hidden = view !== "learn";
  document.getElementById("cc-view-board")!.hidden = view !== "board";
  document.getElementById("cc-view-tasks")!.hidden = view !== "tasks";
  document.getElementById("cc-view-feed")!.hidden = view !== "feed";
  document.getElementById("cc-view-alarms")!.hidden = view !== "alarms";
  document.getElementById("cc-view-trash")!.hidden = view !== "trash";
  document.getElementById("cc-view-office")!.hidden = view !== "office";
  if (view !== "office") officeStopWatch(); // ★0.14.44 B5 탭을 떠나면 건강 확인을 멈춘다
  // 오피스 탭 전면 모드 — cc-body의 대시보드 폭 상한(780px)을 해제해 3D를 창 크기에 연동(cc-glance 패턴).
  document.body.classList.toggle("cc-office", view === "office");
  document.querySelectorAll("#cc-tabs .cc-tab").forEach((b) =>
    b.classList.toggle("active", (b as HTMLElement).dataset.view === view),
  );
  if (view === "live") {
    refreshHw();
    refreshControlCenter(); // 탭 복귀 즉시 본문 갱신(B-6 가드로 이탈 중엔 재생성 안 했으므로)
  }
  if (view === "eff") refreshEfficiency();
  if (view === "skills") refreshSkills();
  if (view === "sessions") refreshSessions();
  if (view === "weekly") refreshWeekly();
  if (view === "learn") refreshLearn();
  if (view === "board") refreshBoard();
  if (view === "tasks") refreshTasks();
  if (view === "feed") {
    // 탭 진입 시 대기 렌더 상한을 되살린다 — '더 보기'로 푼 확장이 세션 내내 상주하면
    // 5초 주기 refreshFeed 가 매번 전건 DOM 을 재구성한다(상한을 둔 취지가 사라진다).
    feedPendingExpanded = false;
    feedDeptExpanded.clear();
    void refreshFeed(false, true);
  }
  if (view === "alarms") renderAlarmHistory();
  if (view === "trash") void refreshTrash();
  if (view === "office") openOfficeView();
}

// 메타버스 오피스 탭 — 로컬 브리지(127.0.0.1:8642, 3D 실시간 오피스)를 iframe으로 내장.
// 탭 진입 시에만 로드(상시 연결 방지).
// ★0.14.44 B5·B6: 화면이 아직 실리지 않았을 때만 앱 백엔드 `office_health`(브리지의 실제 응답 확인)를 3초(3분 뒤부터 15초)마다 부르고,
//   탭을 떠나거나 패널을 닫으면 멈춘다. 새 setInterval 없이 setTimeout 연쇄(탭 틱 수 핀 불변). 문구·판정은 officetab.ts(순수) —
//   터미널 명령은 화면 어디에도 없다. 화면이 실린 뒤의 문제는 화면 안 배너(office-boot.js)가 맡는다 — 탭 안내와 겹치지 않는다.
//   자산이 없으면(B6) 맥은 앱 세션당 1회 스스로 `repair_office_assets` 를 부르고(백엔드가 상한을 지킨다), 단추는 사람이 누를 때만(manual).
const OFFICE_URL = "http://127.0.0.1:8642/";
let officeWatchGen = 0; // 확인 루프의 세대 — 탭을 떠나거나 다시 열면 올라가 낡은 루프가 스스로 끝난다
let officeWatchTimer: number | undefined;
let officeWatchSince = 0;
let officeRepairing = false;
let officeRepairOutcome: OfficeCtx["repairOutcome"] = "none";
function officeStopWatch() {
  officeWatchGen++;
  if (officeWatchTimer !== undefined) {
    clearTimeout(officeWatchTimer);
    officeWatchTimer = undefined;
  }
}
function officeRenderHint(text: string, buttonLabel: string) {
  const hint = document.getElementById("cc-office-hint");
  const txt = document.getElementById("cc-office-hint-text");
  const btn = document.getElementById("cc-office-repair") as HTMLButtonElement | null;
  if (!hint || !txt || !btn) return;
  hint.hidden = text === "";
  if (txt.textContent !== text) txt.textContent = text;
  btn.hidden = buttonLabel === "";
  if (btn.textContent !== buttonLabel) btn.textContent = buttonLabel;
}
async function officeRunRepair(manual: boolean, gen: number) {
  if (officeRepairing) return;
  officeRepairing = true;
  try {
    const r = (await invoke("repair_office_assets", { manual })) as { status?: string } | null;
    const o = repairOutcomeOf(r?.status);
    officeRepairOutcome = o === "retry" ? "none" : o;
  } catch {
    officeRepairOutcome = "failed";
  } finally {
    officeRepairing = false;
  }
  // 복구 뒤 바로 한 번 다시 확인한다(성공 여부는 건강 확인이 판정 — 명령의 종료코드를 믿지 않는다).
  if (gen === officeWatchGen) {
    if (officeWatchTimer !== undefined) clearTimeout(officeWatchTimer);
    officeWatchTimer = setTimeout(() => void officeWatchTick(gen), 300) as unknown as number;
  }
}
async function officeWatchTick(gen: number) {
  if (gen !== officeWatchGen) return;
  officeWatchTimer = undefined;
  const frame = document.getElementById("cc-office-frame") as HTMLIFrameElement | null;
  if (!frame) return;
  let h: unknown = null;
  try {
    h = await invoke("office_health");
  } catch {
    h = null; // 호출 실패 — 준비 중으로 본다(브리지가 없을 때와 같은 안내)
  }
  if (gen !== officeWatchGen) return; // 기다리는 사이 탭을 떠났다
  const plan = planOfficeTab(h, { elapsedMs: Date.now() - officeWatchSince, repairing: officeRepairing, repairOutcome: officeRepairOutcome, isWindows: IS_WINDOWS });
  if (plan.loadFrame) {
    officeRenderHint("", "");
    if (!frame.src) frame.src = OFFICE_URL;
    return; // 실렸다 — 확인을 멈춘다
  }
  frame.removeAttribute("src"); // 화면이 실리지 않은 상태에서는 빈 틀을 두지 않는다
  officeRenderHint(plan.text, plan.buttonLabel);
  if (plan.autoRepair && !officeRepairing) void officeRunRepair(false, gen);
  if (plan.nextPollMs > 0) officeWatchTimer = setTimeout(() => void officeWatchTick(gen), plan.nextPollMs) as unknown as number;
}
document.getElementById("cc-office-repair")?.addEventListener("click", () => {
  officeRepairOutcome = "none";
  void officeRunRepair(true, officeWatchGen);
});
function openOfficeView() {
  if (!document.getElementById("cc-office-frame")) return;
  officeStopWatch();
  officeWatchSince = Date.now();
  officeRepairOutcome = "none"; // 탭을 다시 열면 처음부터(복구 실패의 잔상을 끌고 가지 않는다)
  void officeWatchTick(officeWatchGen);
}

// ─── S8-UI 휴지통 탭 (오너 명령 삭제의 화면 절반) ──────────────────────────────────────────────
// ★이 화면은 **판정하지 않는다**: 무엇을 고를 수 있는가(`deletable`)·왜 거부됐는가(`reason_code`)·
//   무엇이 지워졌는가(`outcome`)는 전부 데몬이 준 값이고, 문구 조립과 확인 판정은 순수 모듈
//   trashconfirm.ts(시험으로 잠금)가 한다. 그래서 화면과 데몬의 판정이 갈라질 자리가 없다.
// ★없는 것 셋(설계 Q1·Q2): '전부 선택'·'오래된 것 전부' 단추가 없고, 항목이 하나여도 확인 문구
//   타이핑을 요구하며, 거부에 '그래도 지우기' 선택지가 없다.
// ★데몬이 없거나 낡으면 **빈 휴지통으로 보이지 않는다**(R-7) — 오류를 그대로 적는다.
let trashSelected = new Set<string>();
let trashEntries: TrashEntry[] = [];
let trashOrderGen = 0; // 결과 읽기의 세대 — 새 명령이 뜨면 올라가 낡은 연쇄가 스스로 끝난다
let trashOrderTimer: number | undefined;
let trashDeleting = false; // 두 번 누름 방지(데몬도 `busy` 로 거절한다 — 여기선 창의 중복 명령만 막는다)
const TRASH_POLL_MS = 1000;
const TRASH_POLL_MAX = 1200; // 20분 — 그 뒤엔 '성공'도 '실패'도 주장하지 않고 원장을 가리킨다
// ★S8 재착륙 §1 — 미리보기 폴링(델타 상태 전이표 「500ms 타이머 폴링 시작, 스피너 표시」).
const TRASH_PREVIEW_POLL_MS = 500;
let trashPreviewTimer: number | undefined;
let trashPreviewGen = 0; // 모달을 닫으면 올라가 낡은 폴링 연쇄가 스스로 끝난다

function trashStopPoll() {
  trashOrderGen++;
  if (trashOrderTimer !== undefined) {
    clearTimeout(trashOrderTimer);
    trashOrderTimer = undefined;
  }
}

// ★모달 닫기 / 취소 행 — **폴링 타이머를 취소하고 결과를 무시한다**(델타 상태 전이표).
//   데몬에 취소를 보내지 않는다: 그런 동사가 없고, 배경 순회는 자기 상한까지 완주한 뒤
//   빗장을 놓고 스스로 폐기된다(그 설계가 「취소가 또 하나의 막힘이 되지 않게」 한 자리다).
function trashStopPreviewPoll() {
  trashPreviewGen++;
  if (trashPreviewTimer !== undefined) {
    clearTimeout(trashPreviewTimer);
    trashPreviewTimer = undefined;
  }
}

function trashSetStatus(text: string) {
  const el = document.getElementById("cc-trash-status");
  if (el) el.textContent = text;
}

function trashSetNotice(text: string) {
  const el = document.getElementById("cc-trash-notice");
  if (!el) return;
  el.textContent = text;
  el.hidden = text === "";
}

// 오래된 것부터(설계 6.2). 스탬프를 모르는 항목은 끝에 두고, 같은 값끼리는 이름 순 — 결정론 정렬.
function trashSortedEntries(list: TrashEntry[]): TrashEntry[] {
  const byName = (a: TrashEntry, b: TrashEntry) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0);
  return [...list].sort((a, b) => {
    if (a.stamp_epoch == null && b.stamp_epoch == null) return byName(a, b);
    if (a.stamp_epoch == null) return 1;
    if (b.stamp_epoch == null) return -1;
    if (a.stamp_epoch !== b.stamp_epoch) return a.stamp_epoch - b.stamp_epoch;
    return byName(a, b);
  });
}

function trashSelectedNames(): string[] {
  return trashSortedEntries(trashEntries)
    .filter((e) => trashSelected.has(e.name) && trashSelectable(e))
    .map((e) => e.name);
}

function trashSyncDeleteButton(supported: boolean) {
  const btn = document.getElementById("btn-cc-trash-delete") as HTMLButtonElement | null;
  if (!btn) return;
  const n = trashSelectedNames().length;
  btn.disabled = trashDeleting || !supported || n === 0;
  btn.textContent = n === 0 ? "고른 항목 삭제" : `고른 항목 삭제 (${n})`;
}

// 탭 본문 — `trash.list` 응답을 그대로 그린다(이름은 파일 이름이므로 textContent 로만 넣는다).
function renderTrash(payload: {
  root?: string;
  entries?: TrashEntry[];
  strays?: { name: string; why: string }[];
  ledger_writable?: boolean;
  delete_supported?: boolean;
}) {
  const host = document.getElementById("cc-trash-list");
  if (!host) return;
  const rootEl = document.getElementById("cc-trash-root");
  if (rootEl) rootEl.textContent = payload.root ?? "";
  const supported = payload.delete_supported !== false;
  const notes: string[] = [];
  if (!supported) notes.push("이 빌드에서는 삭제가 꺼져 있습니다 — 목록과 표시는 그대로 동작합니다.");
  if (payload.ledger_writable === false)
    notes.push("기록 파일을 쓸 수 없어 삭제 명령이 진행되지 않습니다 — 기록할 수 없는 삭제는 하지 않습니다.");
  for (const s of payload.strays ?? []) notes.push(`${s.name}: ${s.why} — 목록에서 다루지 않습니다.`);
  trashSetNotice(notes.join("\n"));

  host.textContent = "";
  const entries = trashSortedEntries(payload.entries ?? []);
  if (entries.length === 0) {
    const empty = document.createElement("div");
    empty.className = "cc-board-note";
    empty.textContent = "휴지통이 비어 있습니다.";
    host.appendChild(empty);
    trashSyncDeleteButton(supported);
    return;
  }
  const nowEpoch = Date.now() / 1000;
  for (const e of entries) {
    const row = document.createElement("div");
    row.className = "cc-trash-item";
    const head = document.createElement("div");
    head.className = "ct-head";
    if (trashSelectable(e)) {
      const cb = document.createElement("input");
      cb.type = "checkbox";
      cb.checked = trashSelected.has(e.name);
      cb.addEventListener("change", () => {
        if (cb.checked) trashSelected.add(e.name);
        else trashSelected.delete(e.name);
        trashSyncDeleteButton(supported);
      });
      head.appendChild(cb);
    } else {
      // 고를 수 없는 항목에는 체크박스를 두지 않는다(설계 6.2) — 사유는 아래 표지가 말한다.
      const lock = document.createElement("span");
      lock.className = "ct-lock";
      lock.textContent = "고를 수 없음";
      head.appendChild(lock);
    }
    const name = document.createElement("span");
    name.className = "ct-name";
    name.textContent = e.name;
    const size = document.createElement("span");
    size.className = "ct-size";
    size.textContent = trashSizeText(e.size);
    head.append(name, size);
    row.appendChild(head);

    const chips = trashChips(e);
    if (chips.length) {
      const chipBox = document.createElement("div");
      chipBox.className = "ct-chips";
      for (const c of chips) {
        const chip = document.createElement("span");
        chip.className = "cc-chip";
        chip.textContent = c;
        chipBox.appendChild(chip);
      }
      row.appendChild(chipBox);
    }
    for (const line of trashAgeLines(e, nowEpoch)) {
      const age = document.createElement("div");
      age.className = "ct-age";
      age.textContent = line;
      row.appendChild(age);
    }
    const kids = document.createElement("div");
    kids.className = "ct-kids";
    const shown = e.children_depth1.slice(0, 50);
    kids.textContent = `안에 있는 것(첫 단계 ${shown.length}/${e.children_total}): ${shown.join(", ") || "(없음)"}`;
    row.appendChild(kids);
    host.appendChild(row);
  }
  trashSyncDeleteButton(supported);
}

function renderTrashUnavailable(text: string) {
  const host = document.getElementById("cc-trash-list");
  if (host) host.textContent = "";
  const rootEl = document.getElementById("cc-trash-root");
  if (rootEl) rootEl.textContent = "";
  trashSetNotice(text);
  trashSyncDeleteButton(false);
}

// 5초 주기(다른 탭과 같은 타이머)와 탭 진입에서 부른다. ★실패를 '빈 휴지통'으로 접지 않는다.
async function refreshTrash() {
  if (!document.getElementById("cc-trash-list")) return;
  let payload: Parameters<typeof renderTrash>[0];
  try {
    payload = (await invoke("trash_list")) as Parameters<typeof renderTrash>[0];
  } catch (e) {
    trashEntries = [];
    trashSelected.clear();
    renderTrashUnavailable(trashUnavailableText(e));
    return;
  }
  trashEntries = payload?.entries ?? [];
  // 사라진 항목의 선택은 버린다 — 없는 이름을 미리보기로 보내지 않는다.
  for (const n of [...trashSelected]) if (!trashEntries.some((e) => e.name === n)) trashSelected.delete(n);
  renderTrash(payload ?? {});
}

// 확인 모달 — factoryResetConfirmModal 규약 계승(textContent 주입·자동교정 차단·불일치 사유 표시).
// ★기본 포커스는 **취소**다(설계 6.2 3항): Enter 한 번이 삭제로 이어지는 길을 두지 않는다.
// ★`confirm()` 은 이 WebView 에서 억제되므로 DOM 모달만 쓴다(설계 6.3).
type TrashPreview = {
  confirm_id?: string | null;
  digest?: string | null;
  entries?: { name: string; nodes: number; bytes: number }[];
  refused?: { name: string; reason_code: string; boundary: string | null; detail: string }[];
};

// ★미리보기 + 확인 모달 — **모달은 기다린다. 그러나 막는 방식으로 기다리지 않는다**(2단계 심사 판정문).
//   열리는 즉시 스피너와 진행 수치를 보이고, `trash_preview_start` 로 잡을 띄운 뒤 500ms 타이머로
//   `trash_preview_poll` 을 돈다. 타이핑은 **ready 에서만** 열린다(대기 중엔 입력이 비활성이다).
//   상태 전이표 그대로다(`DESIGN-S8-DELTA-RELAND-1-R2.md:67`~`:74`):
//     running → 진행 갱신 · ready → 요약 + 타이핑 활성 · failed → 사유 + 재시도 안내 ·
//     expired → 만료 고지 + 「다시 미리보기」 · job_unknown(데몬 재시작) → 새 미리보기 요구 ·
//     모달 닫기 → 폴링 타이머 취소 · 중복 요청 → `preview_busy`(기다리지 않고 거부).
//   ★사유 문구는 **전부 순수 모듈의 표**에서 온다 — 화면이 사유를 다시 지어내지 않는다.
function trashConfirmModal(names: string[]): Promise<{ ok: boolean; prev: TrashPreview | null }> {
  return new Promise((resolve) => {
    const ov = document.createElement("div");
    ov.className = "modal-overlay";
    ov.innerHTML =
      `<div class="modal"><h3></h3>` +
      `<div class="ct-wait"><span class="dept-spinner"></span><span class="ct-wait-text"></span></div>` +
      `<p class="modal-label" style="white-space:pre-wrap;max-height:46vh;overflow-y:auto"></p>` +
      `<input class="modal-input" type="text" disabled />` +
      `<div class="modal-hint" aria-live="polite"></div>` +
      `<div class="modal-btns"><button class="modal-no">취소</button>` +
      `<button class="modal-yes" disabled>삭제</button></div></div>`;
    (ov.querySelector("h3") as HTMLElement).textContent = "휴지통에서 삭제 — 되돌릴 수 없습니다";
    const waitRow = ov.querySelector(".ct-wait") as HTMLElement;
    const waitText = ov.querySelector(".ct-wait-text") as HTMLElement;
    const label = ov.querySelector(".modal-label") as HTMLElement;
    const inp = ov.querySelector(".modal-input") as HTMLInputElement;
    const yes = ov.querySelector(".modal-yes") as HTMLButtonElement;
    const no = ov.querySelector(".modal-no") as HTMLButtonElement;
    const hint = ov.querySelector(".modal-hint") as HTMLElement;
    for (const [k, v] of PURGE_INPUT_GUARDS) inp.setAttribute(k, v);
    label.textContent = TRASH_PREVIEW_WAIT_LINE;
    waitText.textContent = "확인하는 중…";
    const gen = ++trashPreviewGen;
    const done = (ok: boolean, prev: TrashPreview | null) => {
      trashStopPreviewPoll();
      ov.remove();
      resolve({ ok, prev });
    };
    // 대기 표시를 끝낸다(스피너는 **끝날 때만** 사라진다 — 끝나지 않았는데 사라지면 멈춘 것처럼 보인다).
    const stopWaiting = () => {
      waitRow.hidden = true;
    };
    // 거부·만료·모르는 잡 — 사유는 순수 모듈의 표에서, 행동 안내는 그 표의 `action` 에서 온다.
    const refuse = (code: string, detail: string) => {
      const r = trashRefusalText(code);
      stopWaiting();
      const again =
        r.action === "preview_again"
          ? "다시 미리보기를 하세요 — 아무 것도 지우지 않았습니다."
          : "아무 것도 지우지 않았습니다.";
      label.textContent = detail ? `${r.text}\n${again}\n\n(${detail})` : `${r.text}\n${again}`;
      inp.disabled = true;
      yes.disabled = true;
      trashSetStatus(r.text);
      stickyToast("trash-preview", "watchdog", "휴지통 — 확인하지 못했습니다", `${r.text}\n${detail}`);
    };
    // ready — 데몬이 **확인한 항목만** 보여주고, 그때 비로소 타이핑을 연다.
    const ready = (prev: TrashPreview) => {
      stopWaiting();
      dismissToast("trash-preview");
      const shown = prev.entries ?? [];
      const refused = prev.refused ?? [];
      if (!prev.confirm_id || !prev.digest || shown.length === 0) {
        // 하나도 확인되지 않았다 — 사유만 적고 타이핑을 열지 않는다(모달에 '그래도 지우기'가 없다).
        const why = refused.map((r) => `${r.name} — ${trashRefusalText(r.reason_code).text}`).join("\n");
        label.textContent = why || "확인된 항목이 없습니다 — 지우지 않았습니다.";
        inp.disabled = true;
        yes.disabled = true;
        trashSetStatus(why || "확인된 항목이 없습니다 — 지우지 않았습니다.");
        if (why) stickyToast("trash-preview", "watchdog", "휴지통 — 지우지 않았습니다", why);
        return;
      }
      const confirmNames = shown.map((s) => s.name);
      const modalEntries: TrashEntry[] = confirmNames.map((n) => {
        const base = trashEntries.find((x) => x.name === n);
        const m = shown.find((s) => s.name === n)!;
        return {
          ...(base ?? {
            name: n,
            interrupted_deleting: false,
            deletable: true,
            root_mtime_age_secs: 0,
            stamp_epoch: null,
            old_by_stamp: false,
            children_depth1: [],
            children_total: 0,
            sole_copy_advisory: false,
            producer_chip: "",
            size: { state: "pending" },
          }),
          size: { state: "measured", value: { bytes: m.bytes, nodes: m.nodes } },
        };
      });
      const lines = [...trashModalLines(modalEntries, Date.now() / 1000)];
      if (refused.length) {
        lines.push("");
        lines.push("이번에 지우지 않는 것(데몬이 거부했습니다):");
        for (const r of refused) lines.push(`• ${r.name} — ${trashRefusalText(r.reason_code).text}`);
      }
      lines.push("");
      lines.push(`계속하려면 아래에 그대로 입력하세요: ${trashRequiredPhrase(confirmNames)}`);
      label.textContent = lines.join("\n");
      inp.disabled = false;
      inp.placeholder = trashRequiredPhrase(confirmNames);
      inp.addEventListener("input", () => {
        yes.disabled = !trashPhraseMatches(inp.value, confirmNames);
        hint.textContent = trashMismatchHint(inp.value, confirmNames);
      });
      yes.addEventListener("click", () => {
        if (!yes.disabled) done(true, prev);
      });
      trashSetStatus("확인 문구를 입력하면 삭제합니다.");
    };
    // 폴링 연쇄 — 새 setInterval 0(setTimeout 연쇄 · 탭 틱 수 핀 불변).
    const poll = async (jobId: string) => {
      if (gen !== trashPreviewGen) return;
      let st: {
        status?: string;
        progress?: { nodes: number; elapsed_secs: number };
        result?: TrashPreview;
        refusal?: { reason_code?: string; detail?: string };
      };
      try {
        st = (await invoke("trash_preview_poll", { jobId })) as typeof st;
      } catch (e) {
        // 데몬이 다시 떴거나 잡이 사라졌다 — 새 미리보기를 요구한다(옛 결과를 짜맞추지 않는다).
        if (gen !== trashPreviewGen) return;
        refuse(String(e).split(":")[0], String(e));
        return;
      }
      if (gen !== trashPreviewGen) return;
      if (st.status === "running") {
        const pg = st.progress;
        waitText.textContent = pg
          ? `확인하는 중… 노드 ${pg.nodes.toLocaleString()} · ${pg.elapsed_secs}초`
          : "확인하는 중…";
        trashPreviewTimer = setTimeout(() => void poll(jobId), TRASH_PREVIEW_POLL_MS) as unknown as number;
        return;
      }
      if (st.status === "ready" && st.result) {
        ready(st.result);
        return;
      }
      if (st.status === "expired") {
        refuse(TRASH_PREVIEW_EXPIRED_CODE, "");
        return;
      }
      refuse(st.refusal?.reason_code ?? "unknown", st.refusal?.detail ?? "");
    };
    const start = async () => {
      let job: { job_id?: string };
      try {
        job = (await invoke("trash_preview_start", { names })) as { job_id?: string };
      } catch (e) {
        // 단일 플라이트 거부(`preview_busy`)도 이 길로 온다 — 기다리지 않고 사유를 적는다.
        if (gen !== trashPreviewGen) return;
        refuse(String(e).split(":")[0], String(e));
        return;
      }
      if (gen !== trashPreviewGen) return;
      if (!job?.job_id) {
        refuse("unknown", "데몬이 job_id 를 주지 않았습니다");
        return;
      }
      void poll(job.job_id);
    };
    no.addEventListener("click", () => done(false, null));
    ov.addEventListener("click", (ev) => {
      if (ev.target === ov) done(false, null);
    });
    document.body.appendChild(ov);
    setTimeout(() => no.focus(), 50);
    void start();
  });
}

function renderTrashResult(order: TrashOrder, total: number) {
  const box = document.getElementById("cc-trash-result");
  trashSetStatus(trashOrderProgressText(order, total));
  if (!box) return;
  box.textContent = "";
  for (const e of order.per_entry) {
    const t = trashOutcomeText(e);
    const row = document.createElement("div");
    row.className = `ct-outcome ${t.severity}`;
    row.textContent = t.text;
    box.appendChild(row);
  }
}

// 결과 읽기 — 새 setInterval 을 만들지 않는다(setTimeout 연쇄 · 탭 틱 수 핀 불변).
// ★탭을 떠나도 멈추지 않는다: 실패를 조용히 흘려보내지 않으려면 결과를 끝까지 읽어야 한다.
async function trashPollOrder(orderId: string, total: number, gen: number, polls: number) {
  if (gen !== trashOrderGen) return;
  let order: TrashOrder | null = null;
  try {
    order = (await invoke("trash_order", { orderId })) as TrashOrder;
  } catch (e) {
    // 데몬이 다시 뜨면 order 를 잊는다 — 그때는 원장이 정본이라고 말한다(성공 주장 금지).
    if (gen !== trashOrderGen) return;
    trashDeleting = false;
    trashSetStatus(TRASH_ORDER_UNKNOWN);
    stickyToast("trash-order", "watchdog", TRASH_DELETE_UNCERTAIN_TITLE, `${TRASH_ORDER_UNKNOWN} (${e})`);
    void refreshTrash();
    return;
  }
  if (gen !== trashOrderGen) return;
  renderTrashResult(order, total);
  if (order.finished == null) {
    if (polls >= TRASH_POLL_MAX) {
      trashDeleting = false;
      trashSetStatus(TRASH_ORDER_UNKNOWN);
      stickyToast("trash-order", "watchdog", "휴지통 삭제 — 아직 끝나지 않았습니다", TRASH_ORDER_UNKNOWN);
      return;
    }
    trashOrderTimer = setTimeout(
      () => void trashPollOrder(orderId, total, gen, polls + 1),
      TRASH_POLL_MS,
    ) as unknown as number;
    return;
  }
  trashDeleting = false;
  const severity = trashOrderSeverity(order);
  const detail = order.per_entry.map((e) => trashOutcomeText(e).text).join("\n");
  // 실패는 소리내어(sticky) — 성공은 사라지는 알림으로 충분하다(설계 6.2 4항).
  if (severity === "ok") {
    dismissToast("trash-order");
    toast("feed", "휴지통 삭제 완료", detail);
  } else {
    stickyToast(
      "trash-order",
      "watchdog",
      severity === "fail" ? "휴지통 삭제 — 끝나지 않은 것이 있습니다" : "휴지통 삭제 — 지우지 않은 것이 있습니다",
      detail,
    );
  }
  trashSelected.clear();
  await refreshTrash();
}

// 삭제 흐름: 고른 이름만 미리보기 → 모달(타이핑 확인) → 명령 → 결과 읽기.
// 데몬이 거부한 이름은 **조용히 빠지지 않고** 모달과 상태줄에 사유가 그대로 적힌다.
async function trashDeleteFlow() {
  if (trashDeleting) return;
  const names = trashSelectedNames();
  if (names.length === 0) return;
  trashDeleting = true;
  trashSyncDeleteButton(true);
  // 무피드백이면 재클릭을 부른다 — 모달이 열리기 **전에** 상태줄이 먼저 말한다(12.U ③).
  trashSetStatus("고른 항목을 확인하는 중입니다(크기를 재고 있습니다)…");
  // ★미리보기는 **모달 안에서** 기다린다(비동기 잡 + 500ms 폴링). 이 `await` 가 기다리는 것은
  //   사람의 판정이고, 그 동안 어떤 RPC 도 파일 순회에 묶여 있지 않다(델타 §1.4 큐 쌍 ⒤).
  const { ok, prev } = await trashConfirmModal(names);
  if (!ok || !prev?.confirm_id || !prev?.digest) {
    trashDeleting = false;
    // 거부·만료·확인 0건의 사유는 **모달과 상태줄에 이미** 적혔다 — 취소만 여기서 말한다.
    if (prev === null) trashSetStatus("취소했습니다 — 아무 것도 지우지 않았습니다.");
    trashSyncDeleteButton(true);
    await refreshTrash();
    return;
  }
  const confirmNames = (prev.entries ?? []).map((e) => e.name);
  trashSetStatus("삭제 명령을 보냈습니다…");
  let ordered: { order_id?: string };
  try {
    ordered = (await invoke("trash_delete", {
      confirmId: prev.confirm_id,
      names: confirmNames,
      digest: prev.digest,
    })) as { order_id?: string };
  } catch (e) {
    // ★MJR-4(델타 §2.2) — 전송 실패는 **두 부류**다. 판정은 순수 모듈이 하고 화면은 그대로 옮긴다.
    //   Class 1(확정적 비실행)만 「지우지 않았습니다」라고 말할 수 있다.
    const rcpt = trashTransportReceipt(String(e).split(":")[0], String(e));
    trashSetStatus(rcpt.status);
    stickyToast("trash-order", "watchdog", rcpt.title, rcpt.body);
    if (rcpt.resend === "blocked") {
      // ★맹목 재전송 차단(화해 프로토콜) — `trashDeleting` 을 **풀지 않는다**: 그 깃발이
      //   `trashSyncDeleteButton` 에서 단추를 계속 잠그므로 주기 갱신이 와도 다시 열리지 않는다.
      //   원장(DELETE-LEDGER.jsonl)을 대조하는 것이 먼저다 — 그 말은 상태줄이 이미 하고 있다.
      trashSyncDeleteButton(true);
      return;
    }
    trashDeleting = false;
    trashSyncDeleteButton(true);
    await refreshTrash();
    return;
  }
  if (!ordered?.order_id) {
    trashDeleting = false;
    trashSetStatus(TRASH_ORDER_UNKNOWN);
    // ★제목의 정의처는 하나다(순수 모듈) — 응답은 왔지만 order_id 가 없는 이 자리도 「알 수 없다」다.
    stickyToast("trash-order", "watchdog", TRASH_DELETE_UNCERTAIN_TITLE, TRASH_ORDER_UNKNOWN);
    return;
  }
  trashStopPoll();
  const box = document.getElementById("cc-trash-result");
  if (box) box.textContent = "";
  void trashPollOrder(ordered.order_id, confirmNames.length, trashOrderGen, 0);
}

// D5: 스킬 버튼 보드 — 카탈로그 큐레이션 렌더 + 일회용 워커 실행 + 산출물 회수(터미널 입력 0회).
async function refreshBoard() {
  ccBoardCatalog = (await invoke("read_board_catalog").catch(() => ({ domains: [], actions: [] }))) as any;
  // 호출수 뱃지 데이터(7d) — 실패는 뱃지 생략(보드 본기능 무영향).
  try {
    const sk = (await invoke("control_skills", { window: "7d" })) as any;
    ccBoardCalls = {};
    for (const x of sk?.summary?.by_skill ?? []) if (x?.name) ccBoardCalls[String(x.name)] = Number(x.calls) || 0;
  } catch {
    /* graceful */
  }
  renderBoardDomains();
  refreshBoardRuns();
  // 회수 패널 — list_dir 재사용(결정론 위치 skill_out_dir)
  const outHost = document.getElementById("cc-board-out")!;
  let dirs: any[] = [];
  try {
    const dir = (await invoke("skill_out_dir")) as string;
    dirs = (await invoke("list_dir", { path: dir })) as any[];
  } catch {
    /* 아직 산출물 없음 */
  }
  outHost.innerHTML =
    !dirs || dirs.length === 0
      ? `<div class="cc-empty">산출물 없음 (~/.cys/_round/skill-out)</div>`
      : dirs
          .map((x: any) => {
            const p = x.path ?? "";
            const nm = x.name ?? p;
            return `<button class="cc-board-out-item" data-path="${ccEsc(p)}">📄 ${ccEsc(nm)}</button>`;
          })
          .join("");
  outHost.querySelectorAll<HTMLElement>(".cc-board-out-item").forEach((b) =>
    b.addEventListener("click", () => { if (b.dataset.path) void openPathChecked(b.dataset.path); }),
  );
}

// 오너 즐겨찾기 pin — localStorage "cys-board-pins"(name 배열). 설계(board-pins.json) 대비 의도적 로컬 축소.
function boardPins(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem("cys-board-pins") || "[]");
    return Array.isArray(v) ? v : [];
  } catch {
    return [];
  }
}
function toggleBoardPin(name: string) {
  const pins = boardPins();
  const i = pins.indexOf(name);
  if (i >= 0) pins.splice(i, 1);
  else pins.push(name);
  localStorage.setItem("cys-board-pins", JSON.stringify(pins));
  renderBoardDomains();
}
// actions(write-a-skill 등)를 스킬 객체로 정규화 — 도메인 스킬과 동일 실행 경로.
function boardActionSkill(a: any): any {
  return {
    name: a.name,
    label: a.label ?? a.name,
    scope: "새 스킬 만들기 (write-a-skill — 일상 워크플로우를 스킬로 codify)",
    success: "SKILL.md 4칸 본문 생성·트리거 명확",
    gate: "hitl",
  };
}
// 보드 버튼 1개 — 클릭=실행, 우클릭=즐겨찾기 토글, pin이면 ★ 표시.
function makeBoardBtn(s: any): HTMLButtonElement {
  const b = document.createElement("button");
  b.className = "cc-board-btn";
  const pinned = boardPins().includes(s.name);
  if (pinned) b.classList.add("pinned");
  const calls = ccBoardCalls[String(s.name)] ?? 0;
  const callChip = calls > 0 ? `<span class="cc-board-calls" title="최근 7일 호출수">${Math.floor(calls)}</span>` : "";
  b.innerHTML = `${pinned ? `<span class="cc-board-pin">★</span>` : ""}${ccEsc(String(s.label ?? s.name ?? ""))}${callChip}`;
  b.title = `${s.scope ?? ""}${s.gate === "hitl" ? " · 미리보기 확인 필요" : ""} · 우클릭=즐겨찾기`;
  b.onclick = () => runSkillButton(s);
  b.oncontextmenu = (e) => {
    e.preventDefault();
    toggleBoardPin(String(s.name));
  };
  return b;
}
// 카탈로그 도메인·actions 렌더 — 검색어(name/label/scope 부분일치) 필터 + 즐겨찾기 상단 그룹.
// 검색은 재fetch 없이 이 함수만 재호출(깜빡임 방지).
function renderBoardDomains() {
  const cat = ccBoardCatalog;
  const q = ccBoardSearch.trim().toLowerCase();
  const match = (s: any) => !q || [s.name, s.label, s.scope].some((x) => String(x ?? "").toLowerCase().includes(q));
  const host = document.getElementById("cc-board-domains");
  if (!host) return;
  host.innerHTML = "";
  // 카탈로그 전체 스킬(acl≤1) 색인 — 즐겨찾기 복제용. actions는 정규화.
  const all = new Map<string, any>();
  for (const d of cat.domains ?? []) for (const s of d.skills ?? []) if ((s.acl ?? 1) <= 1) all.set(s.name, s);
  for (const a of cat.actions ?? []) if ((a.acl ?? 1) <= 1) all.set(a.name, boardActionSkill(a));

  const appendGroup = (title: string, skills: any[]) => {
    if (!skills.length) return;
    const sec = document.createElement("div");
    sec.className = "cc-board-domain";
    sec.innerHTML = `<div class="cc-board-domain-h">${ccEsc(title)}</div>`;
    const wrap = document.createElement("div");
    wrap.className = "cc-board-btns";
    for (const s of skills) wrap.appendChild(makeBoardBtn(s));
    sec.appendChild(wrap);
    host.appendChild(sec);
  };

  // ★ 즐겨찾기(오너 pin) — 카탈로그 스킬 복제, 상단 그룹.
  const pinned = boardPins().map((n) => all.get(n)).filter((s) => s && match(s));
  appendGroup("★ 즐겨찾기", pinned);
  // 비기술자: acl≤1만 (민감/위험 스킬은 카탈로그 미포함=암묵 차단)
  for (const d of cat.domains ?? [])
    appendGroup(d.label ?? d.id ?? "", (d.skills ?? []).filter((s: any) => (s.acl ?? 1) <= 1 && match(s)));
  // SB-4: actions(write-a-skill 등) 1급 노출 — 도메인과 동일 실행 경로(신규 인프라 0)
  appendGroup("도구", (cat.actions ?? []).filter((a: any) => (a.acl ?? 1) <= 1 && match(a)).map(boardActionSkill));
}

// 최근 실행 카드 — skill_runs 폴링 렌더. 상태칩·시작시각·산출물 열기(open_path).
async function refreshBoardRuns() {
  const host = document.getElementById("cc-board-runs");
  if (!host) return;
  let runs: any[] = [];
  try {
    runs = ((await invoke("skill_runs", { limit: 20 })) as any)?.runs ?? [];
  } catch {
    /* 데몬 일시 부재 — 다음 틱 재시도 */
  }
  host.innerHTML = runs.length
    ? runs
        .map((r) => {
          const status = String(r.status ?? "");
          const chip =
            status === "done"
              ? `<span class="cc-run-status done">✅ 완료</span>`
              : status === "failed"
                ? `<span class="cc-run-status failed">❌ 실패${r.exit_note ? ` (${ccEsc(String(r.exit_note))})` : ""}</span>`
                : `<span class="cc-run-status launched">⏳ 진행중</span>`;
          const when = r.started_at ? ccHHMM(Number(r.started_at)) : "";
          const art = r.artifact_dir
            ? `<button class="cc-run-art" data-path="${ccEsc(String(r.artifact_dir))}">📂 산출물</button>`
            : "";
          return `<div class="cc-run-card"><span class="cc-run-label">${ccEsc(String(r.label ?? r.name ?? "?"))}</span><span class="cc-run-when">${ccEsc(when)}</span>${chip}${art}</div>`;
        })
        .join("")
    : `<div class="cc-empty">최근 실행 없음</div>`;
  host.querySelectorAll<HTMLElement>(".cc-run-art").forEach((b) =>
    b.addEventListener("click", () => { if (b.dataset.path) void openPathChecked(b.dataset.path); }),
  );
}

// ───────── Tasks Control Center — 모든 부서의 모든 노드가 지금 하는 업무(관측 전용) ─────────
// 데이터원: org_fleet(본부+각 부서 소켓 org.status fan-out 집계). 신규 DB 없이 기존 set-status
// 자기보고(task/state/context)를 부서 라벨과 함께 그린다. 평시 이벤트 드리븐, 5초 reconcile 폴링은 안전망.
let tasksForwardersEnsured = false;
const CC_TASK_STATE: Record<string, { cls: string; label: string }> = {
  working: { cls: "working", label: "작업중" }, waiting: { cls: "idle", label: "대기" },
  blocked: { cls: "error", label: "막힘" }, done: { cls: "offline", label: "완료" },
};
function ccAge(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  if (s < 60) return `${s}초 전`;
  if (s < 3600) return `${Math.floor(s / 60)}분 전`;
  return `${Math.floor(s / 3600)}시간 전`;
}

async function refreshTasks() {
  if (!tasksForwardersEnsured) {
    tasksForwardersEnsured = true;
    invoke("ensure_dept_forwarders").catch(() => {}); // 전 부서 실시간 push 보장(멱등)
  }
  if (deptOrder.busy) return; // R4 O3: while a press runs nothing interleaves with it; the list is read again after its result
  const seq = ++deptOrder.next; // A4578 S7 F4 method 5: the order is taken before the call
  let fleet: any;
  try {
    fleet = await invoke("org_fleet");
  } catch {
    /* 데몬 일시 부재 — 직전 스냅샷 유지, 다음 틱 재시도 */
    renderTasks(lastFleet);
    return; // A4578 S7 F4b: a failed fleet call is no look at the departments
  }
  if (!applyFleet(fleet, seq)) return; // Q3: asked before a newer answer or a restart's write: dropped whole; the next tick asks again
  renderTasks(lastFleet);
  void lookAtDepts(lastFleet, seq);
}

/** A4578 S7 F4 method 5: a list answer asked at seq is the list unless a newer one or a restart's write came after it was asked (dropped whole, Q3); a department it no longer lists is forgotten (Q1). */
function applyFleet(fleet: any, seq: number, own = false): boolean {
  if ((deptOrder.busy && !own) || seq < deptOrder.fleet || [...deptLooks.values()].some((l) => l.seq > seq)) return false; // own = the press's measure (R4 O3)
  deptOrder.fleet = seq;
  lastFleet = fleet;
  const listed = new Set((fleet?.departments ?? []).map((d: any) => d.socket));
  for (const s of [...deptLooks.keys()]) if (!listed.has(s)) deptLooks.delete(s);
  return true;
}

function renderTasks(fleet: any) {
  const host = document.getElementById("cc-tasks-depts");
  if (!host) return;
  const depts: any[] = fleet?.departments ?? [];
  if (!depts.length) {
    host.innerHTML = `<div class="cc-empty">부서 정보 없음 — 데몬 응답 대기</div>`;
    return;
  }
  // B-6: 재생성 전 펼침 상태 보존 — 구 구현은 이벤트 도착마다 전체 innerHTML 재생성으로
  // 펼쳐둔 task 전문이 즉시 접혔다(긴 업무 읽기 방해).
  const expanded = new Set(
    Array.from(host.querySelectorAll<HTMLElement>(".cc-task-row.expanded")).map((r) => r.dataset.key ?? ""),
  );
  host.innerHTML = (deptOrder.note ? `<div class="cc-dept-note">${ccEsc(deptOrder.note)}</div>` : "") + depts
    .map((d) => {
      const deptKey = String(d.socket_slug ?? d.name ?? "");
      const surfaces: any[] = (d.surfaces ?? []).slice();
      surfaces.sort((a, b) => (a.surface_id ?? 0) - (b.surface_id ?? 0));
      // ★0.14.41(U12 · 리뷰1 #2): '작업중' 계수도 행 판정과 같은 규칙 — 빈 자리·종료 좌석은 빼고, 자기보고는 신선할 때만.
      const tNow = Date.now();
      const working = surfaces.filter((s) => taskSeatIsWorking(s, taskSeatView(s, tNow, HOLLOW_GRACE_UI))).length;
      const deadBadge = d.error && !alertsQuiet("ccFailBadge")
        ? `<span class="cc-fail-badge crit">⚠ ${d.error === "timeout" ? "응답없음" : "도달불가"}</span>`
        : "";
      const head =
        `<div class="cc-tasks-dept-h"><span class="cc-tasks-dept-name">${ccEsc(ownerNamedDept(d.socket, d.display_name ?? d.name ?? ""))}</span>` +
        `<span class="cc-tasks-dept-meta">노드 ${surfaces.length} · 작업중 ${working}</span>${deadBadge}</div>`;
      const look = d.name === "_hq" ? undefined : deptLooks.get(d.socket);
      const dr = look?.seen ? deptRow(look.facts) : null;
      const deptLine = look && dr
        ? `<div class="cc-dept-row">${ccEsc(dr.text)}${dr.small ? `<small>${ccEsc(dr.small)}</small>` : ""}` +
          `${DEPT_BUTTON && dr.button ? `<button class="cc-dept-restart" data-sock="${ccEsc(String(d.socket))}">${dr.button}</button>` : ""}</div>` +
          [...look.notice, look.result ?? ""].filter(Boolean).map((t) => `<div class="cc-dept-note">${ccEsc(t)}</div>`).join("")
        : "";
      const rows = d.error
        ? alertsQuiet("ccTaskError") // ★TOAST: 부서 데몬 오류 안내 행은 그리지 않는다(d.error 데이터·재시도는 그대로)
          ? ""
          : `<div class="cc-empty">${d.error === "timeout" ? "부서 데몬 응답 없음(2초 초과)" : "부서 데몬 연결 실패 — 다운/기동 중"}</div>`
        : surfaces.length === 0
          ? `<div class="cc-empty">노드 없음</div>`
          : surfaces.map((s) => taskRow(s, deptKey)).join("");
      return `<div class="cc-section cc-tasks-dept">${head}${deptLine}${rows}</div>`;
    })
    .join("");
  // 행 클릭 → task 전문 펼치기(요약금지·읽기전용·PTY주입 0) + 보존된 펼침 복원
  host.querySelectorAll<HTMLElement>(".cc-task-row").forEach((row) => {
    if (expanded.has(row.dataset.key ?? "")) row.classList.add("expanded");
    row.addEventListener("click", () => row.classList.toggle("expanded"));
  });
  host.querySelectorAll<HTMLElement>(".cc-dept-restart").forEach((b) => {
    b.addEventListener("click", () => void restartOneDept(depts.find((d) => d.socket === b.dataset.sock)));
  });
}

// A4578 S7: what is known of each department (by socket) at the last look; its answer comes from org_fleet (2 s per department each tick).
async function lookAtDepts(fleet: any, seq: number) {
  const now = Date.now() / 1000;
  const depts: any[] = fleet?.departments ?? [];
  // F4 method 5: each entry exists and its look is claimed before the first await; a write after this look was asked (a newer look, a restart) stands
  const mine = depts.filter((d) => d.name !== "_hq").flatMap((d) => {
    const e: DeptLook = deptLooks.get(d.socket) ?? { seen: false, seq: 0, at: 0, facts: { answer: "unknown", appVersion: "", looks: 0 }, silence: { looks: 0, at: 0 }, notice: [] };
    deptLooks.set(d.socket, e);
    if (e.facts.step || (now - e.at < 10 && (d.error ? failKind(String(d.error)) : "ok") === e.facts.answer)) return []; // every 10 s while its state holds (ADD1); a change at once (R4 I)
    e.at = now;
    return [{ d, e }];
  });
  const hq = depts.find((d) => d.name === "_hq");
  const notes: Record<string, string> = (hq && !hq.error && (await askDept("daemon_status", hq.socket))?.lane_notes) || {};
  const appVersion = String(await invoke("app_version").catch(() => ""));
  await Promise.all(
    mine.map(async ({ d, e }) => {
      const id = d.error ? null : await askDept("daemon_status", d.socket);
      writeLook(e, d, id, seq, now, [id?.start_notice, notes[d.name]].filter((t): t is string => typeof t === "string" && t !== ""), appVersion);
    }),
  );
  renderTasks(lastFleet);
}

/** One measure of department d (its list row, its identify answer) written into its entry unless a later write came first (F4 method 5). A kept outcome is
 *  text only (deptRow); a deletion stays until another daemon answers (Q1). */
function writeLook(e: DeptLook, d: any, id: any, seq: number, now: number, notice: string[], appVersion: string) {
  if (seq < e.seq || seq < deptOrder.fleet) return; // R4 I: only with the list it was asked with, while that list is the newest
  const silence = nextSilence(e.silence, !d.error, now), kept = d.error ? { failed: e.facts.failed, uncertain: e.facts.uncertain } : {}; // an outcome stays while it does not answer
  const deleting = e.facts.deleting && !otherDaemon(e.facts.deletingOf, d.error ? null : identOf(id)) ? { deleting: e.facts.deleting, deletingOf: e.facts.deletingOf } : {};
  Object.assign(e, { seen: true, seq, silence, notice, facts: { answer: d.error ? failKind(String(d.error)) : "ok", version: id?.version, appVersion, looks: silence.looks, refusal: e.facts.refusal, ...kept, ...deleting } });
}

/** A4578 S7 F4 method (design 3): ONE department measured now: a fresh list (applied as any list answer) and, when it answers, its identify; the order is taken
 *  before the first await. measured = the list answered; listed = it is in that list; roster and unread = the roles alive and the roles not readable, sorted. */
async function measureDept(d: any) {
  const seq = ++deptOrder.next, now = Date.now() / 1000;
  const fleet: any = await invoke("org_fleet").catch(() => null);
  const row = fleet?.departments?.find((x: any) => x.socket === d.socket && x.name === d.name);
  const id = row && !row.error ? await askDept("daemon_status", d.socket) : null;
  const e = deptLooks.get(d.socket), applied = !!fleet && applyFleet(fleet, seq, true);
  if (applied && row && e) writeLook(e, row, id, seq, now, e.notice, e.facts.appVersion);
  renderTasks(lastFleet);
  const seats = deptSeats(row?.surfaces), roles = (alive: boolean | null) => [...new Set(seats.filter((s) => s.alive === alive).map((s) => s.role))].sort();
  const ids = (alive: boolean | null) => seats.filter((s) => s.alive === alive).map((s) => `${s.role}@${s.at}`).sort(); // TICKET-BUTTON 1: seat instances, as Rust seat_roles
  return { measured: applied, looks: e?.facts.looks ?? 0, listed: !!row, state: (row?.error ? failKind(String(row.error)) : "ok") as DeptFacts["answer"], id: identOf(id), seats,
    roster: roles(true), unread: roles(null), seatIds: ids(true), unreadIds: ids(null) };
}

function deptSeats(surfaces: any[] | undefined): DeptSeat[] {
  return (surfaces ?? []).map((s) => {
    const alive = s.agent_alive == null ? null : s.agent_alive === true && !s.exited; // null = cannot be read
    return { role: String(s.role ?? ""), alive, working: alive && taskSeatIsWorking(s, taskSeatView(s, Date.now(), HOLLOW_GRACE_UI)), at: s.surface_id == null ? "?" : String(s.surface_id) };
  });
}

// A4578 S7: restart (or start) ONE department from its row; the others keep running (HEAD-RULING-S7-DESIGN-697.md; head 707 2026-12-17).
async function restartOneDept(d: any) {
  if (!DEPT_BUTTON) return; // held for 0.15.6: no path starts a per-department stop or start
  const look = d && deptLooks.get(d.socket);
  if (!look?.seen) return;
  if (promptBinaryPatchBusy) return notifyBinaryPatchBusy();
  if (daemonActionBlocked()) return;
  rotatingDaemon = deptOrder.busy = true; // before the question: a second press is refused while it is open; the list waits (R4 O3)
  const name = ownerNamedDept(d.socket, d.display_name ?? d.name ?? "");
  const show = (f: Partial<DeptFacts>, result?: string) => {
    look.seq = ++deptOrder.next; // F4 method 5: an answer asked before this writes nothing
    look.facts = { ...look.facts, step: undefined, refusal: undefined, failed: undefined, uncertain: undefined, ...f };
    look.result = result;
    if (result && !deptLooks.has(d.socket)) deptOrder.note = `${name}: ${result}`; // R4 V: a department gone from the list still says what happened
    renderTasks(lastFleet);
  };
  const unmeasured = "상태를 확인하지 못했습니다. 목록을 다시 확인해 주십시오."; // Q4: a measure that failed is not a measured change
  try {
    // F4 method (HEAD-RULING-S7-R2-METHOD-707.md; R2-METHOD-DESIGN-706.md 4): S0 is measured at the press; the question, the save check and the result are made
    // from it, and nothing is started unless S1, measured after them, still equals it (state, roster, the daemon on the fields both carry)
    const s0 = await measureDept(d);
    if (!s0.measured) return show({ answer: "unknown" }, unmeasured);
    const act = s0.listed ? allowedAction(look.facts.deleting ? "deleting" : s0.state, look.facts.looks) : null; // the rule the row is drawn by (design 2)
    if (!act) return;
    const start = act === "start";
    if (!start && !fullId(s0.id)) return show({ answer: "unknown" }, unmeasured); // TICKET-BUTTON 2: no restart without the daemon's identity at the press
    const q = restartQuestion(name, s0.seats, s0.state === "gone", s0.state === "silent");
    if (!(await confirmModal(start ? "부서 켜기" : "부서 다시 시작", q, start ? "켜기" : "다시 시작"))) return;
    const s1 = await measureDept(d);
    // TICKET-BUTTON 1: the seat instances (a seat replaced by another of its role is a change); 2: a restart needs the same whole identity at S0 and S1
    const changed = s1.measured && (!s1.listed || s1.state !== s0.state || String(s1.seatIds) !== String(s0.seatIds) || String(s1.unreadIds) !== String(s0.unreadIds) || sameDaemon(s0.id, s1.id) === false);
    if (!s1.measured || (!changed && (start ? hasId(s0.id) && !hasId(s1.id) : !(fullId(s1.id) && sameDaemon(s0.id, s1.id) === true)))) return show({ answer: "unknown" }, unmeasured); // a measured change is said as one (Q4)
    if (changed || allowedAction(look.facts.deleting ? "deleting" : s1.state, s1.looks) !== act) return show({}, "상태가 바뀌었습니다. 목록을 다시 확인해 주십시오."); // R4 P
    show({ step: "직원들의 창을 닫고 다시 켜는 중입니다. 몇 분 걸릴 수 있습니다." });
    // R4 A/B/C (R4-DESIGN-706.md): the press sends what the owner confirmed; the acting side checks the live seats' save state and compares the live department
    // with it before it stops or starts anything (fail closed). No answer within the bound ends the press; the late answer writes nothing.
    const confirmed = { ...s1.id, roster: s1.seatIds, unread: s1.unreadIds }; // TICKET-BUTTON 1: seat instances
    let listedOk = false; // A5834 u3 (gemini minor): one question about listed seats per press - send(true) keeps the answer
    // TICKET-BUTTON 4: "restart anyway" carries what the shown report named (null = he was told the check gave no answer); the acting side holds it to that
    const send = (anyway: boolean, shown?: string[] | null) => Promise.race([
      (start ? invoke("launch_dept_daemon", { name: d.name, confirmed }) : askOverListedSeats((ok) => invoke("rotate_dept_daemon", { name: d.name, force: true, skipDrain: false, confirmed, anyway, shown, listedOk: (listedOk = listedOk || ok) }))).then(() => "", String),
      new Promise<string>((r) => setTimeout(() => r("late"), start ? 180_000 : 360_000)),
    ]);
    let e = await send(false);
    if (e.startsWith("unsaved")) { // B: F3's questions on the acting side's list; yes = the same confirmation once more, compared again (A)
      const v = e.startsWith("unsaved:") ? (JSON.parse(e.slice(8)) as DrainVerifyReport) : null;
      if (!(await confirmModal(v ? "일부 노드 저장 미확인" : "저장 확인 안 됨", v ? drainVerifyReportText(v) : "저장 여부를 확인하지 못했습니다. 그래도 다시 시작할까요?", v ? "그래도 재시작" : "그래도 다시 시작"))) return show({});
      e = await send(true, v ? shownKeys(v) : null);
    }
    if (e === "late") {
      deptOrder.busy = false;
      show({}, "결과를 알 수 없습니다. 목록을 다시 읽는 중입니다.");
      return void refreshTasks();
    }
    const refused: Record<string, string> = {
      dept_changed: "부서가 바뀌었습니다. 목록을 다시 보고 다시 눌러 주십시오.",
      dept_unread: "부서 상태를 지금 읽지 못해 아무것도 하지 않았습니다. 목록을 다시 보고 다시 눌러 주십시오.",
      dept_busy: "이 부서는 아직 다시 시작하는 중입니다. 아무것도 더 하지 않았습니다.",
    };
    if (refused[e.split(":")[0]!]) return show({}, refused[e.split(":")[0]!]);
    if (e) {
      const id1 = await askDept("daemon_status", d.socket); // design 4 step 5: the daemon now against S1's, on the fields both carry
      const o = outcomeAfterError(start, s1, id1?.fail ?? identOf(id1) ?? {}, e);
      if (o) return show(o);
    }
    show({ step: "직원들이 돌아오기를 기다리는 중입니다. 최대 3분.", answer: "ok" });
    let now: DeptSeat[] | null = null;
    for (const end = Date.now() + 180_000; Date.now() < end; await new Promise((r) => setTimeout(r, 3000))) {
      const st = await askDept("org_status", d.socket);
      now = st?.fail ? null : deptSeats(st?.surfaces); // F5: a failed look is no list, never "missing"
      const s = now && seatsBack(s1.roster, now);
      if (s && !s.missing.length && !s.twice.length) break;
    }
    show({}, restartResult(name, s1.roster, now, s1.unread));
  } finally {
    rotatingDaemon = deptOrder.busy = false;
  }
}

function taskRow(s: any, deptKey: string): string {
  const role = String(s.role ?? "?");
  const color = CC_ROLE_COLOR[role] ?? "#64748b";
  const st = s.status; // 자기보고 {state, context_pct, task, age_secs} | null
  const selfReport = st != null;
  // ★0.14.41(U12 · 리뷰1 #2): 사이드바와 같은 규칙 — 자기보고 state 는 신선할 때(≤600초)만 라벨·신뢰 배지로 쓰고,
  //   이름표만 남은 빈 자리는 '빈 자리'로 그린다. 판정은 seatsig.ts taskSeatView(표시 전용).
  const view = taskSeatView(s, Date.now(), HOLLOW_GRACE_UI);
  const freshReport = view.report === "fresh";
  let cls: string, label: string;
  if (view.seat === "offline") {
    cls = "offline";
    label = "오프라인";
  } else if (view.seat === "hollow") {
    cls = "hollow";
    label = "빈 자리";
  } else if (freshReport) {
    const m = CC_TASK_STATE[st.state] ?? { cls: "idle", label: String(st.state) };
    cls = m.cls;
    label = m.label;
  } else {
    const idle = s.idle_secs ?? 999;
    cls = idle > 60 ? "idle" : "working";
    label = (idle > 60 ? "대기" : "활동") + (view.report === "stale" ? " (자기보고 낡음)" : "");
  }
  const trust = freshReport
    ? `<span class="cc-trust-badge self" title="노드가 cys set-status로 직접 보고한 상태">📍자기보고</span>`
    : view.seat === "hollow"
      ? `<span class="cc-trust-badge derived" title="역할 이름표는 있으나 에이전트 프로세스가 보이지 않습니다(데몬: 셸 아래 프로세스 0 · 에이전트 미관측)">⚙파생</span>`
      : view.report === "stale"
        ? `<span class="cc-trust-badge derived" title="자기보고가 낡았습니다(${typeof st.age_secs === "number" ? ccAge(st.age_secs) : "나이 미상"}) — 출력 활동에서 데몬이 추정한 상태">⚙파생</span>`
        : `<span class="cc-trust-badge derived" title="출력 활동에서 데몬이 추정한 상태(자기보고 없음)">⚙파생</span>`;
  const task =
    selfReport && st.task
      ? (freshReport ? "" : "(낡은 보고) ") + String(st.task)
      : view.seat === "hollow"
        ? "(빈 자리 — 에이전트 프로세스가 보이지 않습니다)"
        : "(업무 미보고)";
  // ★WP6-2 — 막대 값은 pickCtx 한 벌(실측 usage.ctx_pct > 신선한 자기보고 · 결측 null). 종전에는 자기보고
  //   전용이라 실측이 있어도 자기보고가 없으면 막대가 비었고, 낡은 자기보고를 그대로 그렸다.
  //   자기보고(src === "self")일 때만 추정 표식(≈ + 툴팁)을 단다. 색상 임계 60/80 은 불변.
  //   실측 없음 + 자기보고 낡음/나이 미상, 또는 좌석 사망(exited ∨ agent_alive=false · 동결값)(src === "stale")은
  //   막대를 **없애지 않고** 값 자리에 `?` 를 그린다 —
  //   오너 원칙 "없으면 없다고 표시하고 그 사실이 보이게 하라". 색상 중립(임계 미적용) · 판정(isHotCtx)은 false.
  //   자기보고도 실측도 없는 노드(src === "none")만 종전대로 빈 칸이다.
  const { pct: ctxPct, src: ctxSrc } = pickCtx(s);
  const ctxEst = ctxSrc === "self";
  const ctx =
    ctxPct != null
      ? `<span class="cc-tbar" style="max-width:130px"${ctxEst ? ' title="노드 자기보고(추정)"' : ""}><span class="cc-tbar-track"><span class="cc-tbar-fill ${ctxPct >= 80 ? "crit" : ctxPct >= 60 ? "warn" : ""}" style="width:${Math.min(100, ctxPct)}%"></span></span><span class="cc-tbar-pct">${ctxEst ? "≈" : ""}${ctxPct}%</span></span>`
      // ★D2-R2(C-30): `stale`(?) 과 `none`(—) 을 **갈라서** 그린다. 종전에 `none` 은 빈 칸이라
      //   "문제 없음"과 구별되지 않았다. 문면은 ctxrender 한 벌에서 온다.
      : ctxBarNoValueHtml(ctxSrc === "stale" ? "stale" : "none");
  const age = selfReport ? ccAge(st.age_secs ?? 0) : `idle ${s.idle_secs ?? 0}s`;
  const stale = selfReport && (st.age_secs ?? 0) > 120 ? " stale" : "";
  return (
    `<div class="cc-task-row${stale}" data-key="${ccEsc(deptKey)}:${s.surface_id ?? "?"}" title="${ccEsc(task)}">` +
    `<span class="cc-dot ${cls}"></span>` +
    `<span class="cc-task-role" style="color:${color}">${ccEsc(role)}</span>` +
    `<span class="cc-task-text">${ccEsc(task)}</span>` +
    ctx +
    `<span class="cc-task-meta">${trust} · ${ccEsc(age)} · ${ccEsc(label)}</span>` +
    `</div>`
  );
}

// 실시간 이벤트(task.changed/status.changed)로 부서×노드 셀 패치 — socket_slug로 부서, surface_id로 노드 식별.
function upsertTaskCell(slug: string, sid: number, payload: Record<string, unknown>) {
  if (!lastFleet?.departments) return;
  const dept = lastFleet.departments.find((d: any) => d.socket_slug === slug);
  if (!dept) return; // 아직 스냅샷에 없는 부서 — 다음 reconcile 폴링이 채운다
  dept.surfaces = dept.surfaces ?? [];
  const status = {
    state: String(payload.state ?? "working"),
    context_pct: payload.context_pct ?? null,
    task: payload.task ?? null,
    age_secs: 0,
  };
  const node = dept.surfaces.find((s: any) => s.surface_id === sid);
  if (node) {
    node.status = status;
    if (payload.role) node.role = payload.role;
  } else {
    dept.surfaces.push({
      surface_id: sid,
      surface_ref: `surface:${sid}`,
      role: payload.role ?? "?",
      status,
      idle_secs: 0,
    });
  }
  if (ccTab === "tasks") renderTasks(lastFleet);
}

let boardBusy = false;
// D5: 버튼 클릭 → 무계약 차단(make_ticket 경유) → 보이는 일회용 워커 실행. gate:hitl은 미리보기 확인 강제.
async function runSkillButton(s: any) {
  if (boardBusy) return;
  boardBusy = true;
  setTimeout(() => (boardBusy = false), 2000); // 연타 디바운스(surface 누적 방지)
  try {
    // 착수 전 자원 게이트 — hard(2)=차단, soft(1)=비차단 경고 toast 후 진행(이 조직 머신은
    // nodes 축이 상시 soft라 모달이면 매 실행이 막힌다 — 실측 2026-07-16). 조회 실패=통과(관측 부재).
    let gate: any = { exit_code: 0 };
    try {
      gate = await invoke("resource_gate_check");
    } catch {
      /* 게이트 조회 실패 — 통과 취급 */
    }
    if (Number(gate?.exit_code) === 2) {
      toast("watchdog", "자원 한계", "watchdog 차단 — 자원(서버·부하)을 정리한 뒤 다시 실행하세요");
      return;
    }
    if (Number(gate?.exit_code) === 1) {
      toast("watchdog", "자원 경고", "시스템 부하가 높은 상태에서 실행합니다(soft)");
    }
    let userInput = "";
    if (s.gate === "hitl") {
      // D6 제품 모드: HITL 입력(신뢰선 라벨·게이트 건너뛰기 금지). fields 있으면 다중 필드, 없으면 단일 원고.
      if (Array.isArray(s.fields) && s.fields.length) {
        const got = await fieldsModal(s.label ?? s.name, s.scope ?? "내용을 입력하세요", s.fields);
        if (got === null) return; // 취소
        userInput = got;
      } else {
        const got = await inputModal(
          s.label ?? s.name,
          s.scope ?? "내용을 입력하세요",
          "여기에 본문 원고나 주제를 붙여넣으세요…",
        );
        if (got === null) return; // 취소
        userInput = got;
      }
    }
    // ★무계약 차단: task-prompt 티켓을 먼저 생성(javis_orchestra 경유). 반환은 {ticket, run_id} 객체.
    const scope = userInput ? `${s.scope ?? ""} · 입력 원고: ${userInput}` : s.scope ?? "";
    const t = (await invoke("make_ticket", {
      task: s.label ?? s.name,
      scope,
      success: s.success ?? "",
      to: "worker",
      slug: s.name,
    })) as any;
    await invoke("run_skill", { name: s.name, ticket: t.ticket, agent: "claude", closeAfter: null, runId: t.run_id });
    // 일회용 워커 pane은 CC 오버레이(z-index 1500) **아래** 작업공간에 뜬다 — CC를 닫아야
    // 보인다(오너 실증 2026-07-03: "CC를 종료해야 나타난다"). 실행 성공 시 자동으로 닫는다.
    setCcOpen(false);
    toast("system", "skill.launched", `${s.label ?? s.name} — 일회용 워커 pane이 열렸습니다`);
  } catch (e) {
    toast("watchdog", "skill.failed", `${s.label ?? s.name} 실행 실패: ${e}`);
  }
}

// RSI 학습 탭 — learn.status(canonical state) 폴링 렌더 + 대기추천은 승인 Feed 탭(cc-view-feed) 재사용.
async function refreshLearn() {
  let state: any = {};
  try {
    state = (await invoke("learn_status")) as any;
  } catch {
    /* 데몬 일시 부재 — 다음 틱 재시도 */
  }
  const rounds = state?.rounds ?? {};
  const keys = Object.keys(rounds);
  const disc = state?.discovery ?? {};
  // gemini REVISE: discovery 값을 ccEsc/Number 없이 innerHTML 보간하면 XSS(오염 state.json) — 안전한
  // 0 이상 정수로 강제(KPI 합산·discovery 행 동일 helper). key/verdict/title은 이미 ccEsc.
  const discNum = (x: any): number => {
    const n = Number(x);
    return Number.isFinite(n) && n >= 0 ? Math.floor(n) : 0;
  };
  const dCap = discNum(disc.capability), dPer = discNum(disc.perspective), dKno = discNum(disc.knowledge);
  const totalStored = keys.reduce((n, k) => n + (rounds[k]?.stored?.length ?? 0), 0);
  const discTotal = dCap + dPer + dKno;

  document.getElementById("cc-learn-kpi")!.innerHTML = (
    [
      ["라운드", String(keys.length), "학습 사이클"],
      ["저장(memory)", String(totalStored), "confirmed/provisional"],
      ["발견", String(discTotal), "기능·관점·지식"],
    ] as [string, string, string][]
  )
    .map(([n, v, sub]) => `<div class="cc-card"><div class="cc-card-val">${v}</div><div class="cc-card-reset">${ccEsc(sub)}</div><div class="cc-card-name">${ccEsc(n)}</div></div>`)
    .join("");

  const vColor: Record<string, string> = { improved: "#3ad07a", regressed: "#e0606a", flat: "#9a9a9a" };
  document.getElementById("cc-learn-timeline")!.innerHTML = keys.length
    ? keys
        .map((k) => {
          const r = rounds[k];
          const v = String(r?.verdict ?? "-");
          // C2 v2: items(state/expires) 칩 — 구 라운드(items 부재)는 칩 0개로 관용(기존 렌더 불변).
          // 값 전부 ccEsc 경유(오염 state.json XSS 방어 — 상단 gemini REVISE와 동일 원칙).
          const its: any[] = Array.isArray(r?.items) ? r.items : [];
          const itemChips = its
            .map((it: any) => {
              const st = String(it?.state ?? "-");
              const ex = it?.expires ? ` ~${String(it.expires)}` : "";
              return `<span class="cc-chip cc-learn-item" title="type: ${ccEsc(String(it?.type ?? "?"))} · expires: ${ccEsc(String(it?.expires ?? "미기록"))}">${ccEsc(String(it?.name ?? "?"))} · ${ccEsc(st + ex)}</span>`;
            })
            .join("");
          return `<div class="cc-learn-row"><span class="cc-learn-round">${ccEsc(k)}</span><span class="cc-learn-verdict" style="color:${vColor[v] ?? "inherit"}">${ccEsc(v)}</span><span class="cc-learn-meta">저장 ${r?.stored?.length ?? 0} · harness ${r?.harness?.length ?? 0}</span>${itemChips}</div>`;
        })
        .join("")
    : `<div class="cc-empty">학습 라운드 기록 없음 — RSI 라운드(javis_rsi.py checkpoint)가 기록을 남기면 여기 표시됩니다</div>`;

  const ribbons: string[] = [];
  for (const k of keys)
    for (const h of rounds[k]?.harness ?? []) {
      // eval:{before,after} 있으면 개선 델타(%p)를 리본에 부기 — 없으면 기존 그대로.
      let delta = "";
      if (h.eval) {
        const bef = Number(h.eval.before), aft = Number(h.eval.after);
        if (Number.isFinite(bef) && Number.isFinite(aft)) {
          const dv = Math.round(aft - bef);
          delta = ` (${dv >= 0 ? "+" : ""}${dv}%p)`;
        }
      }
      ribbons.push(`${k}: ${h.retention ?? "?"}${delta}`);
    }
  document.getElementById("cc-learn-retention")!.innerHTML = ribbons.length
    ? ribbons.map((t) => `<span class="cc-learn-ribbon ${t.includes("keep") ? "keep" : "rollback"}" title="retention: keep=개선 채택 유지 / rollback=회귀로 되돌림">${ccEsc(t)}</span>`).join("")
    : `<div class="cc-empty">채택/롤백 기록 없음</div>`;

  // 📚 자산 성장 — 기억·스킬 개수(+7d 증가)·directives 개정, 각 행에 recent 이름 칩(클릭=open_path).
  const assets = state?.assets ?? {};
  const mem = assets.memory ?? {}, sk = assets.skills ?? {}, dir = assets.directives ?? {};
  const assetChip = (r: any) =>
    `<span class="cc-chip cc-asset-chip" data-path="${ccEsc(String(r.path ?? ""))}" title="${ccEsc(ccAssetDate(r.mtime))}">${ccEsc(String(r.name ?? "?"))}</span>`;
  const assetRows: string[] = [
    `<div class="cc-asset-row"><span class="cc-asset-lab">기억</span><span class="cc-asset-v"><span class="cc-asset-n">${discNum(mem.total)}개</span><span class="cc-dim">+${discNum(mem.added_7d)}/7d</span>${(mem.recent ?? []).map(assetChip).join("")}</span></div>`,
    `<div class="cc-asset-row"><span class="cc-asset-lab">스킬</span><span class="cc-asset-v"><span class="cc-asset-n">${discNum(sk.total)}개</span><span class="cc-dim">+${discNum(sk.added_7d)}/7d</span>${(sk.recent ?? []).map(assetChip).join("")}</span></div>`,
    `<div class="cc-asset-row"><span class="cc-asset-lab">directives</span><span class="cc-asset-v"><span class="cc-dim">최근 7d 개정 ${discNum(dir.changed_7d)}건</span>${(dir.recent ?? []).map(assetChip).join("")}</span></div>`,
  ];
  const assetsHost = document.getElementById("cc-learn-assets");
  if (assetsHost) {
    assetsHost.innerHTML = assetRows.join("");
    assetsHost.querySelectorAll<HTMLElement>(".cc-asset-chip").forEach((c) =>
      c.addEventListener("click", () => {
        if (c.dataset.path) void openPathChecked(c.dataset.path);
      }),
    );
  }

  document.getElementById("cc-learn-discovery")!.innerHTML = (
    [
      ["기능 (도구·스킬·기법)", dCap],
      ["관점 (다각·교차도메인)", dPer],
      ["지식 (새 출처·경로)", dKno],
    ] as [string, number][]
  )
    .map(([l, v]) => `<div class="cc-mix-row"><span class="cc-mix-name">${ccEsc(l)}</span><span class="cc-call-n">${v}</span></div>`)
    .join("");

  // 대기 배지 — 기존 feed에서 learn_proposal pending 필터(승인/거부는 승인 Feed 탭 재사용·중복 UI 0).
  try {
    const f = (await invoke("feed_list", { status: null })) as any;
    const items: any[] = f?.items ?? [];
    const lp = items.filter((i) => i?.status === "pending" && i?.kind === "learn_proposal");
    document.getElementById("cc-learn-pending")!.innerHTML = lp.length
      ? lp.map((i) => `<div class="cc-learn-pending-item">⏳ ${ccEsc(String(i.title ?? "학습 추천"))} <span class="cc-dim">— 승인 Feed 탭에서 승인/거부</span></div>`).join("")
      : `<div class="cc-empty">대기 중 자율추천 없음</div>`;
  } catch {
    document.getElementById("cc-learn-pending")!.innerHTML = `<div class="cc-empty">—</div>`;
  }
}

function renderEfficiency(a: any) {
  const s = a?.summary ?? {};
  const t = s.totals ?? {};
  const prod = s.productivity ?? {};
  const winLab = a?.window === "7d" ? "최근 7일" : a?.window === "all" ? "전체" : "오늘";

  // A-3: "캐시 ROI"(cache_roi_x) 폐기 — 클로드 전 모델 캐시단가=입력의 10%라 항상 0.9인
  // 무정보 상수였다. 재사용율(cache_efficiency)로 대체. B-12: 절감액도 "추정" 명시.
  document.getElementById("cc-eff-kpi")!.innerHTML = (
    [
      ["총 비용", ccMoney(t.cost_usd ?? 0), `${winLab} · 추정`],
      ["🔥캐시 절감", ccMoney(s.cache_savings_usd ?? 0), "재사용 할인 · 추정"],
      ["캐시 재사용율", `${Math.round((s.cache_efficiency ?? 0) * 100)}%`, "입력 중 캐시 히트"],
      ["메시지", String(t.msgs ?? 0), `세션 ${t.sessions ?? 0}`],
      ["토큰", ccFmtTokens(t.tokens ?? 0), "4분해 합"],
    ] as [string, string, string][]
  )
    .map(([n, v, sub]) => `<div class="cc-card"><div class="cc-card-val">${v}</div><div class="cc-card-reset">${ccEsc(sub)}</div><div class="cc-card-name">${ccEsc(n)}</div></div>`)
    .join("");

  // 토큰 4분해 — 가로 스택 바 + 범례
  const tokTotal = CC_TOK_SEG.reduce((acc, [k]) => acc + (t[k] ?? 0), 0) || 1;
  const stack = CC_TOK_SEG.map(([k, , color]) => {
    const v = t[k] ?? 0;
    const pct = (v / tokTotal) * 100;
    return pct > 0 ? `<span class="cc-stack-seg" style="width:${pct}%;background:${color}" title="${ccEsc(k)} ${ccFmtTokens(v)}"></span>` : "";
  }).join("");
  const legend = CC_TOK_SEG.map(([k, lab, color]) => {
    const v = t[k] ?? 0;
    const pct = Math.round((v / tokTotal) * 100);
    return `<span class="cc-leg"><span class="cc-leg-dot" style="background:${color}"></span>${lab} ${ccFmtTokens(v)} <span class="cc-leg-pct">${pct}%</span></span>`;
  }).join("");
  document.getElementById("cc-eff-tokens")!.innerHTML =
    `<div class="cc-stack">${stack}</div><div class="cc-legend">${legend}</div>`;

  // 모델별 비용 — 비용 점유율 바
  const models: any[] = s.by_model ?? [];
  const costMax = Math.max(1e-9, ...models.map((m) => m.cost_usd ?? 0));
  document.getElementById("cc-eff-models")!.innerHTML =
    models.length === 0
      ? `<div class="cc-empty">데이터 없음</div>`
      : models
          .map((m) => {
            const short = (m.model || "?").replace(/^claude-/, "").replace(/\[1m\]$/, "");
            const pct = ((m.cost_usd ?? 0) / costMax) * 100;
            // B-4: 단가표 미적중 모델은 Sonnet 폴백 추정 — 조용히 숨기지 않고 표시
            const unk = m.pricing_known === false ? `<span class="cc-price-unk" title="단가표 미등재 모델 — Sonnet 단가로 추정된 비용">단가미상</span>` : "";
            return `<div class="cc-mix-row"><span class="cc-mix-name" title="${ccEsc(m.model ?? "")}">${ccEsc(short || "?")}${unk}</span><span class="cc-tbar-track"><span class="cc-tbar-fill cc-mix-fill" style="width:${pct}%"></span></span><span class="cc-mix-pct">${ccMoney(m.cost_usd ?? 0)}</span></div>`;
          })
          .join("");

  // 에이전트 믹스 — 토큰 점유율 바
  const agents: any[] = s.by_agent ?? [];
  const agTotal = agents.reduce((acc, x) => acc + (x.tokens ?? 0), 0) || 1;
  document.getElementById("cc-eff-agents")!.innerHTML =
    agents.length === 0
      ? `<div class="cc-empty">데이터 없음</div>`
      : agents
          .map((x) => {
            const pct = Math.round(((x.tokens ?? 0) / agTotal) * 100);
            return `<div class="cc-mix-row"><span class="cc-mix-name">${ccEsc(x.agent ?? "?")}</span><span class="cc-tbar-track"><span class="cc-tbar-fill cc-mix-fill" style="width:${pct}%"></span></span><span class="cc-mix-pct">${pct}%</span></div>`;
          })
          .join("");

  // D3 조직 단위(tier·역할) 비용 — 비용 점유율 바 (by_model 패턴 복제·producer≠evaluator baseline 가시화)
  const tiers: any[] = s.by_tier ?? [];
  const tierMax = Math.max(1e-9, ...tiers.map((x) => x.cost_usd ?? 0));
  document.getElementById("cc-eff-tiers")!.innerHTML =
    tiers.length === 0
      ? `<div class="cc-empty">데이터 없음</div>`
      : tiers
          .map((x) => {
            const pct = ((x.cost_usd ?? 0) / tierMax) * 100;
            return `<div class="cc-mix-row"><span class="cc-mix-name" title="역할 ${ccEsc(x.tier ?? "")}">${ccEsc(x.tier ?? "?")}</span><span class="cc-tbar-track"><span class="cc-tbar-fill cc-mix-fill" style="width:${pct}%"></span></span><span class="cc-mix-pct">${ccMoney(x.cost_usd ?? 0)}</span></div>`;
          })
          .join("");

  // 생산성
  document.getElementById("cc-eff-prod")!.innerHTML = (
    [
      ["턴/세션", (prod.turns_per_session ?? 0).toFixed(1), "메시지/세션"],
      ["토큰/턴", ccFmtTokens(Math.round(prod.tokens_per_turn ?? 0)), "메시지당"],
      ["비용/세션", ccMoney(prod.cost_per_session ?? 0), "세션당"],
      ["세션 길이", ccUptimeStr(Math.round(prod.avg_session_duration_secs ?? 0)), "평균"],
    ] as [string, string, string][]
  )
    .map(([n, v, sub]) => `<div class="cc-stat"><div class="cc-stat-t">${ccEsc(n)}</div><div class="cc-stat-v">${v}</div><div class="cc-stat-sub">${ccEsc(sub)}</div></div>`)
    .join("");
}

// E3 스킬·에이전트 — 실패율 색상(0=초록, ≥10%=경고, ≥30%=위험)
const ccFailSev = (rate: number) => (rate >= 0.3 ? "crit" : rate >= 0.1 ? "warn" : "");
// 호출 TOP 바 1줄 — 라벨·바(점유율)·calls·실패배지
function ccCallRow(name: string, calls: number, max: number, fail: number, rate: number | null): string {
  const pct = max > 0 ? (calls / max) * 100 : 0;
  const badge = fail > 0 && rate != null
    ? `<span class="cc-fail-badge ${ccFailSev(rate)}">✗${fail} ${Math.round(rate * 100)}%</span>`
    : "";
  return `<div class="cc-mix-row"><span class="cc-mix-name" title="${ccEsc(name)}">${ccEsc(name)}</span><span class="cc-tbar-track"><span class="cc-tbar-fill cc-mix-fill" style="width:${pct}%"></span></span><span class="cc-call-n">${calls}</span>${badge}</div>`;
}

function renderSkills(a: any) {
  const s = a?.summary ?? {};
  const t = s.totals ?? {};

  document.getElementById("cc-skills-kpi")!.innerHTML = (
    [
      ["툴 호출", String(t.tool_calls ?? 0), "실행 시도 기준"],
      ["스킬 호출", String(t.skill_calls ?? 0), "Skill 툴"],
      ["위임", String(t.agent_calls ?? 0), "서브에이전트"],
      ["🔥실패율", `${Math.round((t.fail_rate ?? 0) * 100)}%`, `✗ ${t.fail_calls ?? 0}건`],
    ] as [string, string, string][]
  )
    .map(([n, v, sub], i) => {
      const sev = i === 3 ? ccFailSev(t.fail_rate ?? 0) : "";
      return `<div class="cc-card ${sev}"><div class="cc-card-val">${v}</div><div class="cc-card-reset">${ccEsc(sub)}</div><div class="cc-card-name">${ccEsc(n)}</div></div>`;
    })
    .join("");

  // 🔥 반복 실패 — fail desc
  const fails: any[] = s.failures ?? [];
  const failMax = Math.max(1, ...fails.map((x) => x.fail ?? 0));
  document.getElementById("cc-skills-fail")!.innerHTML =
    fails.length === 0
      ? `<div class="cc-empty">실패 이벤트 없음 ✓</div>`
      : fails.map((x) => ccCallRow(x.name ?? "?", x.fail ?? 0, failMax, x.fail ?? 0, x.fail_rate ?? 0)).join("");

  // 스킬 호출 TOP
  const skills: any[] = s.by_skill ?? [];
  const skMax = Math.max(1, ...skills.map((x) => x.calls ?? 0));
  document.getElementById("cc-skills-skills")!.innerHTML =
    skills.length === 0
      ? `<div class="cc-empty">스킬 호출 없음</div>`
      : skills.map((x) => ccCallRow(x.name ?? "?", x.calls ?? 0, skMax, x.fail ?? 0, x.fail_rate ?? 0)).join("");

  // 툴 호출 TOP
  const tools: any[] = s.by_tool ?? [];
  const tlMax = Math.max(1, ...tools.map((x) => x.calls ?? 0));
  document.getElementById("cc-skills-tools")!.innerHTML =
    tools.length === 0
      ? `<div class="cc-empty">데이터 없음</div>`
      : tools.map((x) => ccCallRow(x.name ?? "?", x.calls ?? 0, tlMax, x.fail ?? 0, x.fail_rate ?? 0)).join("");

  // 서브에이전트 위임 — calls + 호출 역할
  const agents: any[] = s.by_agent ?? [];
  const agMax = Math.max(1, ...agents.map((x) => x.calls ?? 0));
  document.getElementById("cc-skills-agents")!.innerHTML =
    agents.length === 0
      ? `<div class="cc-empty">위임 없음</div>`
      : agents
          .map((x) => {
            const roles = (x.by_role ?? []).map((r: any) => `${ccEsc(r.role)}×${r.count}`).join(" · ");
            const pct = agMax > 0 ? ((x.calls ?? 0) / agMax) * 100 : 0;
            return `<div class="cc-mix-row"><span class="cc-mix-name" title="${ccEsc(x.name ?? "")}">${ccEsc(x.name ?? "?")}</span><span class="cc-tbar-track"><span class="cc-tbar-fill cc-mix-fill" style="width:${pct}%"></span></span><span class="cc-call-n">${x.calls ?? 0}</span><span class="cc-agent-roles">${roles}</span></div>`;
          })
          .join("");
}

// E4 세션 — 시각 helper (epoch초 → "MM/DD HH:MM") + 지속시간(초 → "Xm"/"Xh Ym")
function ccShortTime(epoch: number): string {
  const d = new Date(epoch * 1000);
  const p = (x: number) => String(x).padStart(2, "0");
  return `${p(d.getMonth() + 1)}/${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}
function ccDur(secs: number): string {
  const s = Math.round(secs);
  if (s < 60) return `${s}s`;
  if (s < 3600) return `${Math.floor(s / 60)}m`;
  return `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
}
// 활동 리본 — 8px 색상 strip(강도별 불투명도). 빈 칸은 흐리게.
function ccRibbon(buckets: number[]): string {
  const max = Math.max(1, ...buckets);
  return (
    `<span class="cc-ribbon">` +
    buckets
      .map((v) => `<span class="cc-ribbon-cell" style="opacity:${v === 0 ? 0.12 : 0.35 + 0.65 * (v / max)}"></span>`)
      .join("") +
    `</span>`
  );
}

function renderSessions(a: any) {
  let list: any[] = a?.sessions ?? [];
  if (ccSessionsStarOnly) list = list.filter((s) => s.starred);
  const listEl = document.getElementById("cc-sessions-list")!;
  if (list.length === 0) {
    listEl.innerHTML = `<div class="cc-empty">${ccSessionsStarOnly ? "⭐ 세션 없음" : "세션 없음"}</div>`;
  } else {
    listEl.innerHTML = list
      .map((s) => {
        const role = s.role || "?";
        const color = CC_ROLE_COLOR[role] ?? "#64748b";
        const fail = (s.fail_calls ?? 0) > 0 ? `<span class="cc-fail-badge crit">✗${s.fail_calls}</span>` : "";
        const star = s.starred ? "★" : "☆";
        const skill = s.top_skill ? `· ${ccEsc(s.top_skill)}` : "";
        const sel = s.session_id === ccSessionSelected ? " sel" : "";
        // B-8: ⭐노트 표시 — note가 있으면 별 툴팁으로 노출(구 구현은 write-only 데드 컬럼)
        const starTip = s.star_note ? `즐겨찾기 노트: ${s.star_note}` : "즐겨찾기";
        return (
          `<div class="cc-sess-row${sel}" data-sid="${ccEsc(s.session_id)}" style="--rc:${color}">` +
          `<button class="cc-star" data-sid="${ccEsc(s.session_id)}" data-on="${s.starred ? 1 : 0}" title="${ccEsc(starTip)}">${star}</button>` +
          `<span class="cc-sess-when">${ccShortTime(s.ended_at ?? 0)}</span>` +
          `<span class="cc-sess-role">${ccEsc(role)}·${ccEsc(s.agent || "?")}</span>` +
          ccRibbon(s.ribbon ?? []) +
          `<span class="cc-sess-meta">${ccDur(s.duration_secs ?? 0)} · ${s.msgs ?? 0}턴 · ${ccFmtTokens(s.tokens ?? 0)} · ${ccMoney(s.cost_usd ?? 0)} ${skill}</span>` +
          fail +
          `</div>`
        );
      })
      .join("");
    // 행 클릭 → 상세(★PII 가림 모드=집계만이라 드릴다운 비활성), 별 클릭 → 토글
    if (!ccSessionsRedact) {
      listEl.querySelectorAll(".cc-sess-row").forEach((row) =>
        row.addEventListener("click", (e) => {
          if ((e.target as HTMLElement).classList.contains("cc-star")) return;
          openSessionDetail((row as HTMLElement).dataset.sid!);
        }),
      );
    } else {
      document.getElementById("cc-session-detail")!.hidden = true;
    }
    listEl.querySelectorAll(".cc-star").forEach((btn) =>
      btn.addEventListener("click", async (e) => {
        e.stopPropagation();
        const el = btn as HTMLElement;
        const on = el.dataset.on === "1";
        await invoke("control_session_star", { sessionId: el.dataset.sid, starred: !on }).catch(() => {});
        refreshSessions();
      }),
    );
  }
}

async function openSessionDetail(sid: string) {
  ccSessionSelected = sid;
  const el = document.getElementById("cc-session-detail")!;
  el.hidden = false;
  let d: any;
  try {
    d = await invoke("control_session_detail", { sessionId: sid });
  } catch {
    el.innerHTML = `<div class="cc-empty">상세 로드 실패</div>`;
    return;
  }
  const t = d?.summary?.totals ?? {};
  const tl: any[] = d?.timeline ?? [];
  const head =
    `<div class="cc-h">세션 상세 · ${ccEsc(sid.split("/").pop() || sid)} ${ccSourceBadge("control.session_detail")}</div>` +
    `<div class="cc-sess-detail-kpi">${ccFmtTokens(t.tokens ?? 0)} 토큰 · ${ccMoney(t.cost_usd ?? 0)} · ${t.msgs ?? 0}턴 · 이벤트 ${tl.length}</div>`;
  const rows =
    tl.length === 0
      ? `<div class="cc-empty">이벤트 없음</div>`
      : tl
          .map((e) => {
            const name = e.is_skill ? `Skill:${e.skill_name ?? "?"}` : e.is_agent ? `Task:${e.agent_type ?? "?"}` : e.tool_name ?? "?";
            const fail = e.exit_code != null && e.exit_code !== 0;
            const tag = e.event_type === "POST_TOOL" ? (fail ? "✗" : "✓") : "▸";
            // HUD-2 근거 추출(우선순위): result_path > evidence > sot_url > sha. 없으면 비점프(graceful·회귀0).
            const ev = String(e.result_path ?? e.evidence ?? e.sot_url ?? e.sha ?? "");
            const jump = ev ? ` cc-evidence" data-evidence="${ccEsc(ev)}` : "";
            return `<div class="cc-tl-row ${fail ? "crit" : ""}${jump}"><span class="cc-tl-tag">${tag}</span>` +
              `<span class="cc-tl-name">${ccEsc(name)}</span><span class="cc-tl-role">${ccEsc(e.role ?? "")}</span>` +
              (ev ? `<span class="cc-tl-jump" title="근거로 이동">↗</span>` : "") +
              `</div>`;
          })
          .join("");
  // B-9(E4 최소구현): 전사 발췌 — 데몬이 세션 파일 꼬리를 온디맨드로 읽어 제공(DB 적재 0)
  const tx: any[] = d?.transcript ?? [];
  const txHtml = tx.length
    ? `<div class="cc-h" style="margin-top:12px">전사 발췌 · 최근 ${tx.length}턴 (턴당 400자)</div>` +
      tx
        .map((m) => `<div class="cc-tx-row ${m.role === "user" ? "user" : "asst"}"><span class="cc-tx-role">${m.role === "user" ? "👤" : "🤖"}</span><span class="cc-tx-text">${ccEsc(String(m.text ?? ""))}</span></div>`)
        .join("")
    : `<div class="cc-sess-note">전사 발췌 없음(구 세션이거나 파일 접근 불가 — 이벤트 타임라인 참조)</div>`;
  el.innerHTML = head + `<div class="cc-timeline">${rows}</div>` + txHtml;
  // HUD-2: 근거 행 클릭 위임 — innerHTML 재생성마다 재바인딩(producer≠evaluator UI)
  el.querySelectorAll<HTMLElement>(".cc-tl-row.cc-evidence").forEach((row) =>
    row.addEventListener("click", () => jumpEvidence(row.dataset.evidence!)),
  );
}

// HUD-2: 근거 1개 문자열 → 종류 판별 후 점프(로컬경로/SHA/외부URL). open_url은 Rust측 HARD 화이트리스트 게이트.
function jumpEvidence(ev: string) {
  if (!ev) return;
  if (/^https?:\/\//.test(ev)) {
    invoke("open_url", { url: ev }).catch(() =>
      toast("watchdog", "🔒 근거 링크 차단", `허용 목록 외 도메인: ${ev}`),
    );
  } else if (/^[0-9a-f]{7,40}$/i.test(ev)) {
    toast("feed", "🔗 커밋 근거", ev); // SHA — 표시(점프 대상 없음)
  } else {
    void openPathChecked(ev); // 실패 사유(비존재·실행형)별 정확한 안내는 헬퍼가 담당
  }
}

// HUD-5: 출처+신선도 배지(화면 파싱 금지·환각0 UI). source=출처 라벨, ts=관측 epoch(없으면 신선도 생략).
function ccSourceBadge(source: string, ts?: number): string {
  let fresh = "";
  if (ts) {
    const age = Math.max(0, Math.round(Date.now() / 1000 - ts));
    fresh = age > 120 ? ` · <span class="stale">${Math.round(age / 60)}분 전</span>` : "";
  }
  return `<span class="cc-source-badge">📍 ${ccEsc(source)}${fresh}</span>`;
}

// E5 추세·주간 — WoW 델타 KPI·일별 오버레이·효율 리더·스킬 자산
function ccDelta(d: number | null): string {
  if (d == null) return `<span class="cc-delta">신규</span>`;
  const up = d >= 0;
  const cls = up ? "up" : "down";
  return `<span class="cc-delta ${cls}">${up ? "▲" : "▼"} ${Math.abs(d).toFixed(0)}%</span>`;
}
function renderWeekly(a: any) {
  const s = a?.summary ?? {};
  const wow = s.wow ?? {};
  const fmt: Record<string, (v: number) => string> = {
    tokens: (v) => ccFmtTokens(v),
    cost: (v) => ccMoney(v),
    sessions: (v) => String(v),
    msgs: (v) => String(v),
  };
  const label: Record<string, string> = { tokens: "토큰", cost: "비용", sessions: "세션", msgs: "메시지" };
  document.getElementById("cc-weekly-wow")!.innerHTML = ["tokens", "cost", "sessions", "msgs"]
    .map((k) => {
      const w = wow[k] ?? {};
      return `<div class="cc-card"><div class="cc-card-val">${fmt[k](w.this ?? 0)}</div><div class="cc-card-reset">${ccDelta(w.delta_pct ?? null)} vs 지난주</div><div class="cc-card-name">${label[k]}</div></div>`;
    })
    .join("");

  // 일별 오버레이 — this(채움)·last(테두리) 7일 막대
  const daily = s.daily ?? {};
  const tw: number[] = daily.this ?? [];
  const lw: number[] = daily.last ?? [];
  const dmax = Math.max(1, ...tw, ...lw);
  document.getElementById("cc-weekly-daily")!.innerHTML =
    `<div class="cc-wk-overlay">` +
    tw.map((v, i) => {
      const lh = Math.round(((lw[i] ?? 0) / dmax) * 100);
      const th = Math.round((v / dmax) * 100);
      return `<span class="cc-wk-day" title="D${i + 1} · 이번주 ${ccFmtTokens(v)} / 지난주 ${ccFmtTokens(lw[i] ?? 0)}"><span class="cc-wk-last" style="height:${lh}%"></span><span class="cc-wk-this" style="height:${th}%"></span></span>`;
    }).join("") +
    `</div><div class="cc-wk-legend"><span class="cc-leg"><span class="cc-leg-dot" style="background:#00d4ff"></span>이번주</span><span class="cc-leg"><span class="cc-leg-dot" style="background:#475569"></span>지난주</span></div>`;

  // 효율 리더 — 토큰 점유율 바 + 세션/스킬다양성
  const leaders: any[] = s.leaders ?? [];
  const lmax = Math.max(1, ...leaders.map((x) => x.tokens ?? 0));
  document.getElementById("cc-weekly-leaders")!.innerHTML =
    leaders.length === 0
      ? `<div class="cc-empty">데이터 없음</div>`
      : leaders
          .map((x) => {
            const role = x.role || "?";
            const color = CC_ROLE_COLOR[role] ?? "#64748b";
            const pct = ((x.tokens ?? 0) / lmax) * 100;
            return `<div class="cc-mix-row" style="--rc:${color}"><span class="cc-mix-name">${ccEsc(role)}</span><span class="cc-tbar-track"><span class="cc-tbar-fill cc-mix-fill" style="width:${pct}%"></span></span><span class="cc-call-n">${ccFmtTokens(x.tokens ?? 0)}</span><span class="cc-agent-roles">${x.sessions ?? 0}세션 · 스킬 ${x.skill_diversity ?? 0}종</span></div>`;
          })
          .join("");

  // 스킬 자산 — 신규/휴면/최다
  const asset = s.skill_asset ?? {};
  const chips = (arr: string[], cls: string) =>
    (arr ?? []).length === 0 ? `<span class="cc-empty-inline">없음</span>` : (arr ?? []).map((n: string) => `<span class="cc-chip ${cls}">${ccEsc(n)}</span>`).join("");
  const top: any[] = asset.top ?? [];
  document.getElementById("cc-weekly-skills")!.innerHTML =
    `<div class="cc-asset-row"><span class="cc-asset-lab">🆕 신규</span><span class="cc-asset-v">${chips(asset.new, "new")}</span></div>` +
    `<div class="cc-asset-row"><span class="cc-asset-lab">💤 휴면</span><span class="cc-asset-v">${chips(asset.dormant, "dormant")}</span></div>` +
    `<div class="cc-asset-row"><span class="cc-asset-lab">🔝 최다</span><span class="cc-asset-v">${top.length === 0 ? `<span class="cc-empty-inline">없음</span>` : top.slice(0, 8).map((t) => `<span class="cc-chip top">${ccEsc(t.name)} ${t.calls}</span>`).join("")}</span></div>`;
}

function renderControlCenter(d: any) {
  const fleet: any[] = d.fleet ?? [];
  const active = fleet.filter((f) => f.state === "working");
  const online = fleet.filter((f) => f.state !== "offline");
  const ratio = online.length ? Math.round((active.length / online.length) * 100) : 0;
  const live = active.length > 0;

  const badge = document.getElementById("cc-livebadge")!;
  badge.textContent = live ? "LIVE" : "IDLE";
  badge.className = "cc-badge " + (live ? "live" : "idle");

  const radar = document.getElementById("cc-radar")!;
  radar.classList.toggle("active", live);
  document.getElementById("cc-radar-val")!.textContent = `${ratio}%`;
  document.getElementById("cc-radar-sub")!.textContent = `${active.length}/${online.length} 활성`;

  ccUptimeBase = d.uptime_secs ?? 0;
  ccUptimeFetchedAt = Date.now() / 1000;

  // B-6: Live 뷰 본문은 live 탭이 보일 때만 재생성 — 구 구현은 어느 탭에서든 5초마다
  // 숨겨진 Live DOM 전체를 다시 그렸다(불필요 재생성). 헤더(배지·레이더·업타임)는 항상 갱신.
  if (ccTab === "live") {
    renderLiveBody(d, fleet);
  }

  document.getElementById("cc-footer")!.textContent =
    `cys Control Center · v${d.version ?? ""} · 대시보드 5초 · 하드웨어 2초 갱신`;
}

function renderLiveBody(d: any, fleet: any[]) {
  const agg = ccAggRate(fleet);
  renderAccounts();
  // KPI 5h/7d = 계정 병합 데이터의 "최고 사용 계정" max. 서브텍스트=그 계정 라벨. 계정 부재 시 ccAggRate 폴백.
  document.getElementById("cc-kpi")!.innerHTML = ["5h", "7d"]
    .map((lab) => {
      const m = ccAcctMax(lab);
      const w = agg[lab];
      const used = m ? Math.round(m.used) : w ? Math.round(w.used) : 0;
      const name = lab === "5h" ? "세션 (5h)" : "주간 (7d)";
      const sub = m ? ccAcctLabel(m.acct) : w ? ccReset(lab, w.reset) : "";
      const tip = m
        ? "최고 사용 계정 기준"
        : lab === "5h"
          ? "최근 5시간 rate limit 사용률 (전 노드 최대값)"
          : "최근 7일 rate limit 사용률 (전 노드 최대값)";
      return `<div class="cc-card ${sevClass(used, 60, 80)}" title="${ccEsc(tip)}"><div class="cc-card-val">${used}%</div><div class="cc-card-reset">${ccEsc(sub)}</div><div class="cc-card-name">${name}</div></div>`;
    })
    .join("");

  document.getElementById("cc-fleet")!.innerHTML = fleet
    .map((f) => {
      const role = f.role ?? "?";
      const color = CC_ROLE_COLOR[role] ?? "#64748b";
      const st = CC_STATE[f.state] ?? CC_STATE.idle;
      // ★D3-R3: 이 화면(control.dashboard)에는 status·exited·agent_alive 가 없다 — pickCtx 로 올리지
      //   않고 실측값 유무만 말한다. 종전에는 null 이면 칸이 **빈 문자열**로 사라졌다(C-30).
      const fc = fleetCtxCell(f);
      const ctx = `<span title="${ccEsc(fc.title)}">${ccEsc(fc.text)}</span>`;
      return `<div class="cc-fleet-row" style="--rc:${color}"><span class="cc-fleet-name">${ccEsc(role)}</span><span class="cc-fleet-agent">${ccEsc(f.agent ?? "")}</span><span class="cc-fleet-ctx">${ctx}</span><span class="cc-dot ${st.cls}"></span><span class="cc-fleet-state">${st.label}</span></div>`;
    })
    .join("");

  document.getElementById("cc-token-bars")!.innerHTML = ["5h", "7d"]
    .map((lab) => {
      const m = ccAcctMax(lab);
      const w = agg[lab];
      const used = m ? Math.round(m.used) : w ? Math.round(w.used) : 0;
      const reset = m ? m.reset : w ? w.reset : null;
      const name = lab === "5h" ? "세션" : "주간";
      return `<div class="cc-tbar"><span class="cc-tbar-lab">${name}</span><span class="cc-tbar-track"><span class="cc-tbar-fill ${sevClass(used, 60, 80)}" style="width:${Math.min(100, used)}%"></span></span><span class="cc-tbar-pct">${used}%</span><span class="cc-tbar-reset">${reset != null ? ccReset(lab, reset) : ""}</span></div>`;
    })
    .join("");

  const c = d.consumption ?? {};
  document.getElementById("cc-token-stats")!.innerHTML = (
    [
      // B-12: ccMoney 통일 — toFixed(2)는 $1 미만 소액을 "$0.00"으로 소실시켰다
      ["오늘 비용", ccMoney(c.today_cost_usd ?? 0), "추정"],
      ["최근 1시간", ccFmtTokens(c.last_1h_tokens ?? 0), "토큰"],
      // C-5: today_input은 input+cache_creation 합 — "입력"으로만 쓰면 오독
      ["오늘 소비", ccFmtTokens(c.today_tokens ?? 0), `입력+캐시생성 ${ccFmtTokens(c.today_input ?? 0)}`],
      ["세션 수", String(c.session_count ?? 0), `메시지 ${c.today_msgs ?? 0}`],
    ] as [string, string, string][]
  )
    .map(([t, v, sub]) => `<div class="cc-stat"><div class="cc-stat-t">${t}</div><div class="cc-stat-v">${v}</div><div class="cc-stat-sub">${sub}</div></div>`)
    .join("");

  // 모델 믹스 — 모델별 토큰 점유율 (claude/codex/agy 어느 모델에 얼마나)
  const mix = (c.model_mix ?? {}) as Record<string, number>;
  const mixRows = Object.entries(mix).sort((a, b) => b[1] - a[1]);
  const mixTotal = mixRows.reduce((s, [, v]) => s + v, 0) || 1;
  document.getElementById("cc-model-mix")!.innerHTML =
    mixRows.length === 0
      ? ""
      : `<div class="cc-mix-h">모델 믹스</div>` +
        mixRows
          .map(([m, v]) => {
            const pct = Math.round((v / mixTotal) * 100);
            const short = (m || "?").replace(/^claude-/, "").replace(/\[1m\]$/, "");
            return `<div class="cc-mix-row"><span class="cc-mix-name">${ccEsc(short || "?")}</span><span class="cc-tbar-track"><span class="cc-tbar-fill cc-mix-fill" style="width:${pct}%"></span></span><span class="cc-mix-pct">${pct}%</span></div>`;
          })
          .join("");

  const spark: number[] = d.sparkline ?? [];
  const max = Math.max(1, ...spark);
  document.getElementById("cc-spark")!.innerHTML =
    `<div class="cc-spark-label" title="최근 12시간 토큰 소비 추이(30분 단위)">12h</div><div class="cc-spark-bars">` +
    spark.map((v) => `<span class="cc-spark-bar" style="height:${Math.max(2, Math.round((v / max) * 100))}%" title="${ccFmtTokens(v)}"></span>`).join("") +
    `</div>`;
}

// 하드웨어 모니터링 — control.hw 2초 폴링 (CPU 코어별·GPU·NPU·MEM 실시간)
async function refreshHw() {
  if (!ccOpen || ccTab !== "live") return;
  try {
    renderHw(await invoke("control_hw"));
  } catch {
    /* 데몬 일시 부재 — 다음 틱 재시도 */
  }
}

function renderHw(d: any) {
  const el = document.getElementById("cc-hw");
  if (!el) return;
  const cpu = d.cpu ?? {};
  const mem = d.mem ?? {};
  const gpu = d.gpu ?? {};
  const npu = d.npu ?? {};
  const gb = (b: number) => (b / 1024 / 1024 / 1024).toFixed(1);
  const cores: number[] = cpu.per_core_pct ?? [];
  const cpuPct = Math.round(cpu.total_pct ?? 0);
  const pe = cpu.perf_cores != null && cpu.eff_cores != null ? ` (${cpu.perf_cores}P+${cpu.eff_cores}E)` : "";
  const memU = mem.used ?? 0;
  const memT = mem.total ?? 1;
  const memPct = Math.round((memU / memT) * 100);
  // pct=null → 이 플랫폼에서 측정 경로 없음("—")
  const bar = (lab: string, pct: number | null, right: string, warn = 60, crit = 85) =>
    pct == null
      ? `<div class="cc-tbar"><span class="cc-tbar-lab">${lab}</span><span class="cc-tbar-track"></span><span class="cc-tbar-pct">—</span></div>`
      : `<div class="cc-tbar"><span class="cc-tbar-lab">${lab}</span><span class="cc-tbar-track"><span class="cc-tbar-fill ${sevClass(pct, warn, crit)}" style="width:${Math.min(100, pct)}%"></span></span><span class="cc-tbar-pct">${right}</span></div>`;
  el.innerHTML =
    `<div class="cc-hw-head"><span class="cc-hw-title">CPU ${cores.length}코어${pe}</span><span class="cc-hw-brand">${ccEsc(cpu.brand ?? "")}</span><span class="cc-hw-pct">${cpuPct}%</span></div>` +
    `<div class="cc-core-grid">` +
    cores
      .map((v, i) => {
        const p = Math.round(v);
        return `<span class="cc-core" title="코어 ${i + 1}: ${p}%"><span class="cc-core-fill ${sevClass(p, 60, 85)}" style="height:${Math.max(4, Math.min(100, p))}%"></span></span>`;
      })
      .join("") +
    `</div>` +
    bar(`GPU ${gpu.cores != null ? gpu.cores + "코어" : ""}`, gpu.pct != null ? Math.round(gpu.pct) : null, `${Math.round(gpu.pct ?? 0)}%`) +
    npuRow(npu) +
    bar("MEM", memPct, `${gb(memU)}/${gb(memT)}G`, 70, 90);
}

// NPU 줄 — macOS는 활용률(%) 공개 API가 없어 실측 전력(W)으로 표시(환각 지표 생성 금지).
function npuRow(npu: any): string {
  const lab = `NPU ${npu.cores != null ? npu.cores + "코어" : ""}`;
  const val = npu.watts != null ? `${Number(npu.watts).toFixed(1)}W` : "—";
  return `<div class="cc-tbar" title="macOS는 NPU 활용률을 공개 API로 노출하지 않아 실측 전력(W)으로 표시"><span class="cc-tbar-lab">${lab}</span><span class="cc-tbar-track"></span><span class="cc-tbar-pct">${val}</span></div>`;
}

let fontSize = Number(localStorage.getItem("cys-font-size") || 13);
function applyZoom(delta: number | null) {
  fontSize = delta === null ? 13 : Math.min(32, Math.max(8, fontSize + delta));
  localStorage.setItem("cys-font-size", String(fontSize));
  for (const rt of panes.values()) {
    rt.term.options.fontSize = fontSize;
    fitPane(rt);
  }
}

// 터미널 폰트 선택(cys-font-face · 오너 요청 2026-07-12) — 선택 폰트를 기본 스택 앞에 합성
// (composeFontFamily · CJK 폴백 보존), null=기본. 폰트 메트릭 변화 → 셀 재계산(applyZoom과 동일 패턴).
let fontFace: string | null = localStorage.getItem("cys-font-face");
function applyFontFace(face: string | null) {
  fontFace = face && face.trim() ? face : null;
  if (fontFace === null) localStorage.removeItem("cys-font-face");
  else localStorage.setItem("cys-font-face", fontFace);
  for (const rt of panes.values()) {
    rt.term.options.fontFamily = composeFontFamily(fontFace);
    fitPane(rt);
  }
}

// Control Center 본문 전용 zoom — 터미널 fontSize와 분리(배율 단위).
// WebKit `zoom`을 #cc-body에만 적용(host #cc-panel은 fixed라 zoom 시 위치/스크롤 회귀 → 본문만 확대,
// sticky 헤더·탭은 1.0x 유지). 사이드바(ft/feed)는 터미널 작업공간 폭이라 zoom 비대상(터미널 fit 회귀 방지).
let panelZoom = Math.min(2, Math.max(0.6, Number(localStorage.getItem("cys-panel-zoom")) || 1)); // NaN·범위밖 방어
// CC 자동 배율 — 창 크기에 CC 본문을 비례 연동(오너 요청 2026-07-12: 모든 버튼·섹션이 창과 함께 커지고 작아지게).
// 배율 산식·클램프·합성 상한은 ccscale.ts(순수 로직·단위테스트 대상). 수동 Cmd +/-는 곱으로 합성.
// 오피스 탭은 CSS에서 zoom:1 고정 — 3D는 fit 카메라가 이미 창에 연동되므로 이중 스케일 금지(수동 zoom도 무효, 정책 확정 2026-07-12).
function applyPanelZoomVar() {
  document.documentElement.style.setProperty(
    "--panel-zoom",
    ccEffectiveZoom(panelZoom, window.innerWidth, window.innerHeight).toFixed(3),
  );
}
applyPanelZoomVar(); // 마운트 시 저장된 배율 복원
let panelZoomResizeTimer: number | undefined;
window.addEventListener("resize", () => {
  clearTimeout(panelZoomResizeTimer);
  panelZoomResizeTimer = setTimeout(applyPanelZoomVar, 80) as unknown as number;
});
function applyPanelZoom(delta: number | null) {
  panelZoom = delta === null ? 1 : Math.min(2, Math.max(0.6, +(panelZoom + delta * 0.1).toFixed(2)));
  localStorage.setItem("cys-panel-zoom", String(panelZoom));
  applyPanelZoomVar();
}

let workspaces: Workspace[] = [];
let activeWs = 0;
let wsCounter = 1;
let groups: GroupMeta[] = []; // 06: 그룹 메타 배열(진실원=localStorage)
let groupCounter = 1; // 06: 그룹 id 발급(ws의 wsCounter와 분리)
let focusedSid: number | null = null;
const panes = new Map<string, PaneRuntime>(); // 키 = paneKey(sid, socket)
// ★(0.14.45 · 성찰 M4) Windows 휠 억제 안내 — pane 키당 1회(wheelgate.WinWheelNoticeGate · 순수 판정 · 시험 고정).
const winWheelNotice = new WinWheelNoticeGate();
// 부서 데몬 socket_slug(F3 백엔드 단일진실) → socket 경로. launch_dept_daemon 반환·daemon-event로 채운다.
const socketForSlug = new Map<string, string>();
// 사이드바 노드 신호 캐시(B3) — org.status 응답을 워크스페이스 행 집계용으로 보관.
// ★0.14.41(U12·U4-A5①): 칸 모양은 seatsig.ts SeatSig — 빈 자리(hollow)·수신 시각(at, 성공 조회에서만)이 더해졌다.
type NodeSig = SeatSig;
const nodeSig = new Map<string, NodeSig>(); // 키 = `${socket}#${surface_id}`
// ★0.14.45 좌석별 계정 캐시 — org.status 좌석 행의 `account` 가산 키(같은 10초 틱 · 새 RPC·타이머 0). 키는 nodeSig 와 같다. 표시 전용.
const seatAccts = new Map<string, SeatAcctSig>();
// 신호 낡음 창(3×폴링 주기). 재부팅 직후 Windows 는 같은 조회가 더 걸리므로 그 축에서만 2배(winScaled 관례) —
// 넘기면: 그 좌석은 회색 '미확인'(표시만 · 재기동·회수 판정과 무관).
const SIG_STALE_MS_UI = winScaled(SIG_STALE_MS);
// 빈 자리 유예(무출력 20초 · 좌석 나이 60초)도 같은 관례로 Windows 2배(리뷰1 #4 — 느린 셸 초기화의 거짓 '○빈자리' 차단).
const HOLLOW_GRACE_UI = hollowGraceScaled(winScaled);
let pendingApprovals = 0; // org.status feed.pending 전 소켓 합산(배지 구동 — 이 값만 배지가 쓴다)
// 같은 순회의 **소켓별** 대기 수. 배너("다른 워크스페이스에 N건")가 이 맵을 직접 읽는다.
// ★왜 합계를 나누는가(성찰3 설계렌즈 minor): 종전 배너는 `pendingApprovals - pendingItems.length`
//   라는 **스코프가 다른 두 카운터의 뺄셈**이었다 — 피감수는 기본 데몬 feed_list 목록 길이,
//   감수는 전 소켓 합산이라 (ⓐ부서 데몬 1개가 일시 미응답이면 그 소켓이 0으로 접혀 결과가
//   과소·음수(배너 소실) (ⓑ두 조회 사이 스큐로 과대(→ '다른 워크스페이스에 N건' 오안내)가
//   났다. 소켓별로 갖고 있으면 뺄셈이 사라지고 '기본 소켓이 아닌 것들의 합'을 직접 읽는다.
// 키 = Workspace.socket ?? DEFAULT_SOCKET_KEY(=기본 데몬). 값 = 마지막으로 **성공 조회한** 대기 수.
const pendingBySocket = new Map<string, number>();
// DEFAULT_SOCKET_KEY 의 정의처는 `deptlabel.ts` 다(부서 소켓 비교의 단일 정규화 지점) —
// 이 맵의 키와 이동 버튼 판정이 같은 값을 써야 행이 서로 어긋나지 않으므로 한 곳에서만 선언한다.
// ★결함#4-b(2026-08-22 오너 실사고) — 부서 데몬 대기의 **가시성**.
// 종전 승인 Feed 에는 "다른 워크스페이스(부서 데몬)의 대기 N건은 이 목록에 나오지 않습니다"
// 라는 경고문 한 줄뿐이었다. **어느 부서인지·어디로 가야 하는지**가 없어 부서에서 벌어지는
// 상태(단독 각성·티켓 대기·승인 대기)가 오너 화면에서 통째로 사라졌고, 오너는 "그냥 멈췄다"고
// 체감했다. 수리는 부서별 건수 + 그 부서로 가는 클릭 동선이다.
// ★새 조회를 만들지 않는다: refreshSidebarStatus 가 **이미 같은 순회에서** 소켓별 대기 수를
//   pendingBySocket 에 채워 둔다(추가 RPC 0 · 스큐 0 — 배너 값과 같은 스냅샷).
// ★종전 otherSocketPending(기본 소켓을 뺀 **합계 하나**)을 이 함수가 흡수했다 — 합계는
//   `deptPendingRows().reduce(...)` 로 그대로 나오고, 이제 **어느 부서인지**까지 함께 나온다.
//   합계 성질(파생 아닌 직접 합 · 음수 불가 · 기본 데몬 목록 길이·갱신 시점과 무관)은 불변이다.
// 부서 슬러그 표기(★F5)는 `deptlabel.ts` 의 순수 함수 `deptSlugOfSocket` 에 있다 — 이 파일
// 관례대로 순수 계산은 사이드 모듈에 두고 여기서는 배선만 한다(deptlabel.test.ts 가 회귀 핀).
type DeptPending = { socket: string; label: string; count: number };
const deptPendingRows = (): DeptPending[] => {
  const rows: DeptPending[] = [];
  for (const [sock, cnt] of pendingBySocket) {
    if (sock === DEFAULT_SOCKET_KEY || cnt <= 0) continue;
    // 라벨은 탭 이름(오너가 화면에서 부르는 이름). 탭이 없으면(레지스트리 잔재) 부서 슬러그로
    // 폴백 — 이름을 못 찾았다고 건수를 숨기면 '보이지 않는 대기'가 다시 생긴다.
    // ★F6②: `pending`(부서 데몬 기동 중) 탭도 이름을 갖고 있다 — 제외하면 기동 중인 부서만
    //   부제·라벨이 경로로 떨어져 식별이 나빠진다. 정상 탭을 우선하고 없으면 pending 을 쓴다.
    const ws =
      workspaces.find((w) => !w.seat && !w.deleting && !w.pending && sameSocket(w.socket, sock)) ??
      workspaces.find((w) => !w.seat && !w.deleting && sameSocket(w.socket, sock));
    rows.push({ socket: sock, label: ws?.name ?? deptSlugOfSocket(sock), count: cnt });
  }
  return rows.sort((a, b) => b.count - a.count || a.label.localeCompare(b.label));
};
const root = document.getElementById("root")!;

// ---------- 배경 테마 커스텀 (cys-bg-color) ----------
// 색 선택 시 앱 캔버스(--bg)·캔버스 글자(--canvas-text)·모든 pane xterm 테마를 동기 적용 → 화면 일치.
// null = 기본(다크) 복원. 밝은 배경(휘도>0.5)이면 글자를 어둡게 자동 보정(가독).
// ★크롬 글자 --text는 건드리지 않는다 — 상단바·모달 등 배경이 안 바뀌는 var(--bar) 표면 가독 유지.
let bgColor: string | null = localStorage.getItem("cys-bg-color");
const currentBg = (): string => bgColor ?? DEFAULT_BG;
function applyBgColor(color: string | null): void {
  bgColor = color;
  const bg = color ?? DEFAULT_BG;
  const fg = readableForeground(bg);
  document.documentElement.style.setProperty("--bg", bg);
  document.documentElement.style.setProperty("--canvas-text", fg);
  for (const rt of panes.values()) rt.term.options.theme = { background: bg, foreground: fg };
  if (color === null) localStorage.removeItem("cys-bg-color");
  else localStorage.setItem("cys-bg-color", color);
}
applyBgColor(bgColor); // 마운트 시 저장된 배경색 복원(없으면 기본 유지)

const current = (): Workspace => workspaces[activeWs];

// 그룹의 anchor(부서) ws — anchorSocket이 일치하는 ws. 부서 그룹만 존재.
const anchorWsOf = (g: GroupMeta): Workspace | undefined =>
  g.anchorSocket ? workspaces.find((w) => w.socket === g.anchorSocket) : undefined;

// 부서 workspace는 socket 단위로 유일해야 한다(한 부서 데몬 = 한 탭). 저장·복원 양쪽에서 이 게이트를
// 통과시켜 중복(같은 socket 2탭)·id 중복이 저장→복원→재저장으로 증식하는 것을 차단한다.
// socket=undefined(기본 데몬) ws는 여러 개가 정상이므로 수렴 대상에서 제외.
function normalizeWorkspaces(list: Workspace[]): Workspace[] {
  const seenId = new Set<number>();
  const seenSock = new Map<string, Workspace>();
  const out: Workspace[] = [];
  for (const w of list) {
    if (w.pending) continue; // 런칭 중 임시 placeholder는 저장·복원에서 배제 (미완료 유령 탭 누수 차단)
    if (seenId.has(w.id)) continue;
    if (w.socket && !w.seat) { // ★P17: a seat tab is beside its department tab, never a duplicate of it
      const prev = seenSock.get(w.socket);
      if (prev) {
        // 같은 부서 socket 중복: 비어있지 않은 트리를 우선 보존(사용자 분할 레이아웃 유실 방지)
        if (collectSids(w.tree).length && !collectSids(prev.tree).length) prev.tree = w.tree;
        continue;
      }
      seenSock.set(w.socket, w);
    }
    seenId.add(w.id);
    out.push(w);
  }
  return out;
}

// 06: 그룹 무결성 게이트 — normalizeWorkspaces와 같은 불변식 철학(save·restore 양쪽 통과로 유령/중복 증식 차단).
// 죽은 그룹 참조 청소(ws.groupId가 존재하지 않는 그룹을 가리키면 undefined화) + id중복 제거 + 멤버0 그룹 자동 해체(cmux ungroup 의미).
function normalizeGroups(ws: Workspace[], gs: GroupMeta[]): GroupMeta[] {
  const liveGids = new Set<number>();
  for (const w of ws) {
    if (w.groupId != null && !gs.some((g) => g.id === w.groupId)) w.groupId = undefined; // 죽은 그룹 참조 청소
    else if (w.groupId != null) liveGids.add(w.groupId);
  }
  const seen = new Set<number>();
  return gs.filter((g) => {
    if (seen.has(g.id)) return false; // id 중복 제거
    seen.add(g.id);
    return liveGids.has(g.id); // 멤버 0인 그룹 = 자동 해체
  });
}

function saveLayout() {
  if (!layoutLoaded) return; // ★저장본을 아직 안 읽었다 — 덮어쓰면 사용자의 배치가 영구 소실된다
  const norm = normalizeWorkspaces(workspaces);
  const normG = normalizeGroups(norm, groups); // 06: norm 기준으로 그룹 청소
  groups = normG; // 06: 멤버0 그룹을 모듈 상태에서도 즉시 해체(유령 누적 방지 · 적대검증 교정)
  const activeId = workspaces[activeWs]?.id;
  const a = Math.max(0, norm.findIndex((w) => w.id === activeId));
  // ★G4/G5(2026-09-17 10라운드): 런타임 전용 표식은 **저장하지 않는다**. `pending` 은 normalizeWorkspaces 가
  //   탭째 배제하지만 `deleting`·`stopFailed` 는 **살아 있는 탭**의 일시 상태라 탭을 버릴 수 없다 — 대신
  //   직렬화에서만 턴다. 저장되면 다음 기동이 '삭제 중' 탭을 영영 입양 금지로 보거나(deleting) 이미 정리된
  //   부서에 종료 실패 안내를 계속 그린다(stopFailed). norm 의 원본 객체는 건드리지 않는다(복사본만).
  //   ★0.14.43(GU): 「팀 직접 만들기」 표시 전용 필드(pendingSince·pendingStage·pendingSpawned·createdAt·formationDone·formationView)도 같은 이유로 턴다 —
  //   저장되면 다음 기동이 '이 세션에서 새로 만든 팀' 안내를 되살린다. 첫 map 은 위 핀(wswiring.test.ts)이 한 줄 그대로 못박는다.
  const persisted = norm.map(({ deleting: _d, stopFailed: _s, ...w }) => w).map(
    ({ pendingSince: _ps, pendingStage: _pg, pendingSpawned: _sp, createdAt: _ca, formationDone: _fd, formationView: _fv, ...w }) => w,
  );
  localStorage.setItem(
    LAYOUT_KEY,
    // ★S1 수정1: csoSide — 수동 탭의 CSO 1회 이관을 마친 저장본인가(미완이면 키 자체를 싣지 않는다 = 다음 기동이 한다).
    JSON.stringify({ workspaces: persisted, groups: normG, active: a, counter: wsCounter, groupCounter, csoSide: csoSideDone ? 1 : undefined }),
  );
}

// ★U2(0.14.41): **구멍(음수 sid)은 내보내지 않는다** — 닫기·포커스·유령 수렴·RPC·fit 경로가 전부 이 함수를
// 거치므로, 구멍이 '살아 있는 창'으로 새어 나갈 길이 여기서 한 번에 닫힌다. 구멍은 seatlayout.ts 만 본다.
function collectSids(node: Node | null, out: number[] = []): number[] {
  if (!node) return out;
  if (node.type === "pane") {
    if (node.sid > 0) out.push(node.sid);
  }
  else {
    collectSids(node.a, out);
    collectSids(node.b, out);
  }
  return out;
}

function replaceNode(node: Node, target: number, make: (old: Node) => Node | null): Node | null {
  if (node.type === "pane") {
    return node.sid === target ? make(node) : node;
  }
  const a = replaceNode(node.a, target, make);
  const b = replaceNode(node.b, target, make);
  if (a && b) return { ...node, a, b };
  return a ?? b; // one side removed → collapse to sibling
}

// ---------- pane lifecycle ----------

const b64ToBytes = (b64: string): Uint8Array => {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
};

// Uint8Array → base64. 이미지(수백 KB)에서 fromCharCode(...전체)는 스택오버플로라 32KB 청크로 인코딩.
const bytesToB64 = (bytes: Uint8Array): string => {
  let bin = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(bin);
};

// 클립보드 이미지 MIME → 저장 파일 확장자. 미지·비표준은 png로 폴백.
const imageExtFromMime = (mime: string): string => {
  const m = mime.toLowerCase();
  if (m === "image/jpeg" || m === "image/jpg") return "jpg";
  if (m === "image/gif") return "gif";
  if (m === "image/webp") return "webp";
  return "png"; // image/png 및 기타
};

// surface도 번호 대신 이름 — 기본 자동 제목("surface N"·빈 문자열)이면 현재 디렉토리 경로 표시.
// ★WP13(0.14.53 · 오너 fix F1): 그 서식은 `./panetitle` 로 옮겼다 — 좌석 번호 접두 `[381] ` 와 같은 역할 중복 표시
//   ` (2)` 를 **표시 지점 한 곳**에서 붙이고 순수 함수로 검체를 돌리기 위해서다(저장된 제목·OSC 제목 무변경).

// ---------- ★F-01(0.14.52 · U) pane 헤더 역할 점 — 역할색 + 활동 표지 + 접근 문구를 **한 렌더러**가 칠한다 ----------
// 종전: 모든 역할 점이 무조건 깜박였다(style.css) — 좌석 CLI 가 실제로 일하는지와 무관했다. 이제 깜박임은 데몬이 관측한 '작업 중'에만 붙는다.
//   입력 = surface.list 각 줄의 display_activity(데몬이 자기 6초 리스를 직렬화 때 집행) · 판정 = roleactivity.ts(순수) · 운반 = surfacelist.ts.
// ★쓰기 지점은 셋뿐이고 모두 paintRoleDot 하나를 지난다: 제목 갱신·입양(setRoleDot) · 응답 도착(projectListArrival) · 국소 만료 쓸기(sweepRoleDots).
//   역할만 쓰는 옛 쓰기(배경색·title='역할: …')가 따로 남으면 3초마다 활동 표지·사유·나이를 덮는다(설계 §4 단일 렌더 경로).
// ★바뀐 클래스·속성만 쓴다 — render()·호스트 교체·포커스·스크롤·SeatSig·알림과 무관하다. 무역할 셸은 종전처럼 숨긴다
//   (★WP11: 종료된 역할 좌석 — exited 또는 agent_alive=false — 은 숨기지 않고 회색 X 로 보인다 · 역할은 종료로 지워지지 않는다).
const T_ACTIVITY = activityExpiryMs(T_LIST); // T = 3P + 2D + E — 31 s(mac) / 47 s(Windows) · 요청 시작에 묶인 하드 만료
const roleActivity = new RoleActivityStore(T_ACTIVITY); // 키 = paneKey(sid, socket) · 끝점 수명·표시 세대·순번으로 거부
const dotRoles = new WeakMap<PaneRuntime, string | null>(); // 런타임 → 마지막으로 받은 역할(무역할 = null)
const dotDead = new WeakMap<PaneRuntime, string | null>(); // ★WP11 런타임 → 종료 사유(deadReason · 살아 있음/미측정 = null) — 종료 좌석은 숨기지 않고 회색 X
const listTransport = new SurfaceListTransport({
  now: () => performance.now(),
  deadlineMs: T_LIST,
  resolve: (endpoints) => invoke("resolve_list_endpoints", { endpoints }),
  onArrival: (a) => projectListArrival(a),
});

function setRoleDot(rt: PaneRuntime, role: string | null, dead: string | null = null) {
  dotRoles.set(rt, role);
  dotDead.set(rt, dead);
  paintRoleDot(rt, performance.now());
}

function paintRoleDot(rt: PaneRuntime, nowMs: number) {
  const role = dotRoles.get(rt) ?? null;
  const color = roleDotColor(role);
  if (!color) {
    applyDotPaint(rt.roleEl, HIDDEN_DOT);
    return;
  }
  const dead = dotDead.get(rt) ?? null;
  if (dead !== null) {
    // ★WP11: a dead seat outranks any activity record (its last 'working' must not keep blinking).
    applyDotPaint(rt.roleEl, { visible: true, color, view: "dead", label: `역할: ${role} · 종료됨 · ${dead}` });
    return;
  }
  const p = projectActivity(roleActivity.get(paneKey(rt.sid, rt.socket)), nowMs, T_ACTIVITY);
  applyDotPaint(rt.roleEl, { visible: true, color, view: p.view, label: `역할: ${role} · ${p.text}` });
}

// 칠하기가 실패한 pane 은 안전하게 칠할 수 있으면 '모름'으로 둔다 — 그것도 실패하면 그대로(호스트·스크롤·포커스는 건드리지 않는다).
function paintUnknownSafely(rt: PaneRuntime) {
  try {
    const role = dotRoles.get(rt) ?? null;
    const color = roleDotColor(role);
    if (color) applyDotPaint(rt.roleEl, { visible: true, color, view: "unknown", label: `역할: ${role} · 상태 모름 · 표시 오류` });
  } catch {
    /* 표시만 못 할 뿐이다 */
  }
}

// 국소 만료 쓸기(L = 기존 3초 틱) — 응답이 오지 않아도 U4-5(9 s)·T(31/47 s)가 화면에 닿게 한다. pane 마다 따로 가둔다.
function sweepRoleDots(nowMs: number) {
  for (const rt of panes.values()) {
    try {
      paintRoleDot(rt, nowMs);
    } catch {
      paintUnknownSafely(rt);
    }
  }
}

// 응답 하나의 독립 투영 — 다른 끝점을 기다리지 않는다. 한 줄의 실패(형식 오류 포함)는 그 줄에서 끝나고, 입양용 스냅샷은 건드리지 않는다.
function projectListArrival(a: ListArrival) {
  const rows = (a.value as { surfaces?: unknown } | null)?.surfaces;
  if (!Array.isArray(rows)) return;
  for (const member of a.members) {
    const socket = member === "" ? undefined : member;
    const seen = new Set<string>();
    for (const row of rows) {
      try {
        const sid = (row as { surface_id?: unknown }).surface_id;
        if (typeof sid !== "number") continue;
        const key = paneKey(sid, socket);
        seen.add(key);
        roleActivity.accept(key, a.lifetime, a.startMs, a.receivedMs, (row as { display_activity?: unknown }).display_activity);
        const rt = panes.get(key);
        if (rt) paintRoleDot(rt, a.receivedMs);
      } catch {
        /* 그 줄만 건너뛴다 — 형제 줄의 점은 계속 갱신된다 */
      }
    }
    const prefix = `${member}#`;
    roleActivity.prune((k) => !k.startsWith(prefix) || seen.has(k)); // 사라진 좌석의 기록을 남기지 않는다(유계)
  }
}

// 활동 패스 — refreshPaneTitles 가 **바쁨 가드 앞**, 자기 바깥 catch 안에서 부른다. 끝점마다 소유 원 호출 1개를 독립으로 보내고(launch 는
// 호출부의 list_surfaces 한 줄), 로스터에서 빠진 소켓의 기록을 거둔 뒤, 디스패치가 던져도 국소 만료 쓸기는 반드시 돈다(finally).
function pumpRoleActivity(launch: (socket: string | undefined) => Promise<unknown>) {
  try {
    const roster = workspaces.map((w) => w.socket);
    listTransport.setRoster(roster);
    listTransport.dispatch(launch);
    const members = new Set(roster.map((x) => x ?? ""));
    roleActivity.prune((k) => members.has(k.slice(0, k.lastIndexOf("#"))));
  } finally {
    sweepRoleDots(performance.now());
  }
}

// 가려졌다 돌아올 때 — 옛 '작업 중'을 보이기 전에 만료를 동기로 먼저 판정한다(갱신·리스 연장 없음). 실패는 표시에서 끝난다.
function onVisibilityReturn() {
  if (document.visibilityState !== "visible") return;
  try {
    sweepRoleDots(performance.now());
  } catch {
    /* 다음 3초 틱이 다시 쓴다 */
  }
}
document.addEventListener("visibilitychange", onVisibilityReturn);

// 주기적으로 데몬에 물어 자동 제목 pane의 현재 디렉토리(cd 추적)를 갱신.
// + 외부(CLI launch-agent·cys boot)에서 생성된 역할 노드 surface를 pane으로 자동 입양 —
//   이게 없으면 노드가 데몬 안에서 헤드리스로만 돌고 화면에 보이지 않는다.
let refreshing = false;
let started = false; // start()의 세션 복원이 끝나기 전 인터벌 자동 입양 차단 (이중 생성 방지)
// ★유령 pane 수렴의 2연속 관측 카운터(키 = paneKey). 데몬이 **기록 자체를 모르는** sid 를 트리에서
// 치우되, **단발 응답으로는 치우지 않는다** — 데몬이 한 틱만 부분/빈 목록을 돌려줘도 트리가 통째로
// 증발하면 '터미널에 글자가 하나도 안 보이는' 최악이 된다. 2회 연속 같은 판정일 때만 집행한다.
let ghostStrike = new Map<string, number>();
// ★in-flight 가드(2026-09-16 성찰 1회 · A① 폭주 축 차단): JS 의 시간 상한은 **JS 쪽 포기**일 뿐
// Rust/데몬 쪽 왕복을 취소하지 못한다. 상한만 두고 3초마다 같은 소켓에 새 요청을 또 보내면,
// 응답이 8초 넘게 걸리는 데몬 하나에 요청이 **무계로 쌓인다**(Tauri 는 소켓별 연결을 뮤텍스로
// 직렬화하므로 그대로 대기열이 된다).
//
// ⚠해제 시점이 이 가드의 전부다. `rpcT` 가 포기하는 순간(예: 8초)에 풀면 다음 틱이 같은 소켓에
// 또 요청을 얹어 대기열이 그대로 자란다 — 가드가 있으나 마나가 된다. 그래서 **원 호출이 실제로
// 끝났을 때** 푼다.
// ⚠반대 극단도 막는다: 영원히 끝나지 않는 데몬 때문에 그 소켓이 **영구 skip** 되면 자가치유가
// 그 소켓에서만 죽는다(A③). 그래서 INFLIGHT_RETRY_MS 가 지나면 한 번 더 시도한다 —
// 목적은 '재시도 금지'가 아니라 '재시도 간격을 3초에서 그 값으로 늦추는 것'이다.
// 키 = `org:<socket>` 등 → 아직 끝나지 않은 요청을 보낸 시각(ms). ★F-01: 3초 틱의 list 는 이 가드를 쓰지 않는다 — 나이로 대체·소유 확인 없는 삭제가
//   없는 전용 소유 가드(surfacelist.ts SurfaceListTransport)로 옮겼다. 다른 손님(org·계정·프로브)의 정책은 그대로다.
const inFlight = new Map<string, number>();
const INFLIGHT_RETRY_MS = winScaled(60_000);
function claimFlight(key: string): boolean {
  const since = inFlight.get(key);
  if (since !== undefined && Date.now() - since < INFLIGHT_RETRY_MS) return false;
  inFlight.set(key, Date.now());
  return true;
}
function releaseFlightWhenSettled(key: string, p: Promise<unknown>): void {
  const done = () => void inFlight.delete(key);
  void p.then(done, done); // then(onOk, onErr) — 파생 promise 의 미처리 거부를 만들지 않는다
}
// ★(0.14.41 · U18) 좌석 작업 폴더 막힘 — 이미 알린 좌석(scope|role|path). 판정·문구는 folderaccess.ts.
let cwdBlockedSeen: ReadonlySet<string> = new Set<string>();
async function refreshPaneTitles() {
  // ★0.14.43(R1F-UB · S4 B1): 이번 틱에 **받은** 소켓별 좌석 목록의 (종료 안 한) 역할 — 팀원 부팅 안내의 완료 판정이 쓴다. 새 RPC·새 타이머 0: 이 틱이 어차피 부르는 list_surfaces 의 결과다.
  //   목록을 못 받은 소켓(진행 중 요청·시간 초과·오류)은 키가 없다 → 그 소켓의 판정은 이번 틱에 건너뛴다(완료로도 상한 실패로도 치지 않는다).
  const seatRolesTick = new Map<string, string[] | null>();
  if (!started) return; // start()의 세션 복원이 끝나기 전에는 보내지 않는다(기동 list 원 호출은 adoptStartup 이 끝점 소유로 이어받는다)
  // ★F-01(R3-4): 활동 패스 — 디스패치와 국소 만료는 **바쁨 가드 앞**, 자기 바깥 catch 안. 앞 틱의 입양이 아직 돌아도 점은 갱신된다.
  //   요청은 끝점마다 소유 원 호출 하나(이 줄의 list_surfaces 가 유일한 발송 지점) · 응답마다 독립 투영 · 아래 소비자는 그 응답을 한 번씩만 꺼낸다.
  try {
    pumpRoleActivity((ep) => invoke("list_surfaces", { socket: ep }));
  } catch {
    /* 활동 표시의 실패는 표시에서 끝난다 — 아래 제목·입양·cwd·편성 소비는 그대로 돈다 */
  }
  if (refreshing) return; // 겹친 호출의 이중 입양 방지(입양·제목 소비는 직렬 하나)
  refreshing = true;
  const changedSeatTabs = new Set<number>();
  let adoptedWs = false; // 이번 틱에서 워크스페이스/트리를 고쳤는가(render 필요 판정)
  const blockedTick: CwdBlockedEntry[] = []; // 이번 틱에 모든 소켓에서 모은 cwd_blocked
  let roleMemoChanged = false; // ★U2: 칸의 역할 기억만 바뀌었는가(render 없이 저장만)
  try {
    // 멀티마스터 F4: workspace별 소켓을 순회 — 각 데몬의 surface를 그 소켓 ws에만 귀속시킨다.
    // ★최후 방어선: 탭이 **하나도** 없으면(= 화면 전체 백지) 본부 탭을 즉시 되살린다.
    // ⚠조건을 '본부 탭이 없으면' 으로 넓히지 마라 — 사용자가 본부 탭을 의도적으로 닫은 경우
    //   3초마다 되살아나 닫을 수 없는 탭이 된다(무한 재생성). 여기서 고치는 것은 '백지' 하나다.
    //   '재시작하면 본부 탭이 반드시 있다'는 보장은 start() 의 missingKnownWorkspaces 가 맡는다.
    if (workspaces.length === 0) {
      workspaces.push({ id: wsCounter++, name: UNTITLED, tree: null });
      activeWs = 0;
      adoptedWs = true;
    }
    const sockets = [...new Set(workspaces.map((w) => w.socket))];
    let adopted = false;
    let ordinaryAdopted = false; // ★P17 M3: a row went into an ORDINARY tab's split (the base's reason to re-draw)
    for (const sk of sockets) {
      // ★F-01(R3-4) 소비자: 요청은 위 활동 패스가 이미 보냈다(끝점당 소유 원 호출 1개 — 상한·나이로 풀리거나 대체되지 않는다).
      //   여기서는 **이번 회차에 보낸** 그 원 호출이 끝나기를 상한(T_LIST)까지만 기다리고, 끝점별 최신 미소비 스냅샷을 한 번만 꺼낸다.
      //   상한을 넘기면 이 소켓은 이번 회차 입양만 건너뛴다(원 호출은 취소하지 않는다). 직전 회차 원 호출이 아직이면 기다리지 않는다(쌓지 않는다).
      try {
        const listCall = listTransport.settledFor(sk);
        await rpcT(listCall, T_LIST);
        const got = listTransport.take(sk);
        if (!got) continue; // 받지 못했다(진행 중·시간 초과·오류·이미 소비) — 이 소켓은 이번 틱을 건너뛴다
        const r = got.value as {
          surfaces: {
            surface_id: number;
            title: string;
            role: string | null;
            live_cwd: string | null;
            cwd?: string | null;
            effective_cwd?: string | null;
            cwd_source?: string;
            idle_source?: string;
            account?: unknown;
            exited: boolean;
            agent?: string | null; // ★P17: cysd's surface.list row carries the agent label (handlers.rs surface.list)
            agent_alive?: boolean | null; // ★WP11 deadReason — false = 관측된 사망만(null = 미측정)
            usage?: ObservedUsage | null;
            cwd_blocked?: unknown;
          }[];
        };
        seatRolesTick.set(sk ?? "", deptLiveRoles(r.surfaces)); // ★R1F-UB(S4 B1): 목록을 **받은 뒤에만** 적는다 — 받지 못하면(시간 초과·오류) 이 줄에 닿지 않아 그 소켓의 판정을 건너뛴다
        blockedTick.push(...collectCwdBlocked(r.surfaces, sk ?? ""));
        // ★유령 pane 수렴 — 판정은 wsreconcile.advanceGhostStrikes(순수·유닛 테스트가 고정),
        // 여기는 배선이다. 데몬이 **기록 자체를 모르는** sid 만, **2연속 관측**일 때만 친다.
        // 빈 목록(데몬이 성공적으로 0개를 돌려줌)이면 그 함수가 집행을 보류한다 — cysd 는 소켓
        // accept 를 연 뒤 auto-restore 를 비동기로 돌리므로, 재기동 직후의 빈 목록을 '전부 죽었다'로
        // 읽으면 복원이 끝나기 전에 트리를 통째로 지우고 그 공백을 디스크에 영속시킨다.
        // ★호출 계약: 이 소켓의 **전 워크스페이스 트리 합집합**을 한 번에 넘긴다(소켓당 1회).
        const knownIds = new Set(r.surfaces.map((s) => s.surface_id));
        // ★U2·U3(0.14.41) 역할 맵 두 벌 — 배치용은 종료 좌석을 **null**(역할 없음)로 본다: 종료된 옛 master 가
        //   대표로 한 번 더 세어져 대표 칸에 master 가 둘이 되던 반례(반박 U3 D4). 기억용은 종료 좌석을 '모름'
        //   으로 둔다 — 종료 직전 칸의 역할 기억을 지우면 곧 이어질 구멍 보류가 역할을 잃는다.
        const bySid = new Map(r.surfaces.map((s) => [s.surface_id, s] as const));
        const roleOf: RoleOf = (x) => {
          const s = bySid.get(x);
          return s ? (s.exited ? null : s.role) : undefined;
        };
        const memoOf: RoleOf = (x) => {
          const s = bySid.get(x);
          return s && !s.exited ? s.role : undefined;
        };
        for (const w of workspaces) {
          if ((w.socket ?? undefined) !== (sk ?? undefined)) continue;
          try {
            if (annotateRoles(w.tree, memoOf)) roleMemoChanged = true; // 바뀐 틱에만 저장(매 틱 쓰기 0)
          } catch {
            /* 기억만 못 할 뿐 — 수렴·입양은 계속된다 */
          }
        }
        const sockSids: number[] = [];
        for (const w of workspaces) {
          if ((w.socket ?? undefined) !== (sk ?? undefined) || !w.tree) continue;
          sockSids.push(...collectSids(w.tree));
        }
        const step = advanceGhostStrikes(ghostStrike, sockSids, knownIds, (sid) => paneKey(sid, sk), `${sk ?? ""}#`);
        ghostStrike = step.next;
        for (const sid of step.evict) {
          // ★U2: 역할을 기억한 칸은 떼지 않고 구멍으로 보류한다(데몬 재기동·로테이트 중 앱이 떠 있던 경우 —
          //   새 세대의 같은 역할 창이 그 칸으로 돌아온다). 셸·일회용 칸은 종전대로 뗀다.
          if (!holdRolePane(sid, sk, Date.now() + ROLE_SLOT_GRACE)) detachPane(sid, sk);
          forgetDaemonEpoch(sk); // 유령 = 데몬 재기동 신호 — 저장된 세대를 '모름'으로
          adoptedWs = true;
        }
        if (step.evict.length) reanchorAuto(sk, roleOf); // 유령이 빠진 자리의 쏠림을 편다(반박 U3 D7)
        // ★WP13: 같은 역할이 둘 이상인지는 **이 소켓의 목록**에서 센다(부서마다 master 가 하나씩 있는 것은 중복이 아니다).
        const dupRoles = dupRoleCounts(r.surfaces);
        for (const s of r.surfaces) {
          const rt = panes.get(paneKey(s.surface_id, sk));
          if (!rt) continue;
          renderUsage(rt.usageEl, s.exited ? null : s.usage); // 종료 pane은 배지 제거 (혼동 방지)
          setRoleDot(rt, s.role, deadReason(s)); // 역할 점도 동일 주기 갱신(★F-01 단일 렌더러 — 활동 표지·사유·나이를 보존 · ★WP11 종료 = 회색 X)
          if (rt.titleEl.isContentEditable) continue; // 이름 편집 중에는 덮어쓰지 않음
          rt.titleEl.textContent =
            paneTitle(s.surface_id, s.title, s.live_cwd, s.exited ? undefined : dupRoles.get(s.role ?? "")) +
            (s.exited ? " [exited]" : orderListSuffix(s));
          rt.titleEl.title = paneDetails(s);
          rt.titleEl.dataset.stored = s.title ?? ""; // ★WP13·R1 이름 변경의 출발값(표시 문자열이 아니라 데몬이 가진 제목)
        }
        // 자동 입양: 그 소켓의 role surface 중 UI에 없는 것 → '같은 소켓을 가진 ws'에만 표출.
        // ★소켓 일치 가드 — 부서A 노드가 부서B 탭에 잘못 입양되는 격리 누수 차단(검증 mustFix).
        // role 우선순위(master>cso>worker>reviewer) 정렬 — 부서 첫 입양 시 master가 첫 pane(좌측·focus)이 되도록.
        // ★U2·U3(0.14.41): 순서 = seatPriority(대표 칸 술어와 같은 모듈) · 붙이는 곳 = adoptSeat(① 같은 역할
        //   구멍 = 원래 칸에 결속 → ② 없으면 대표 1/3 규칙 · 대상 탭은 master 가 있는 탭 우선).
        for (const s of [...r.surfaces].sort((a, b) => seatPriority(a.role) - seatPriority(b.role))) {
          // ★P17: a labelled Codex row is routed before the no-role filter (a Codex seat without a role is still a Codex seat).
          if (s.exited || (!s.role && !isCodexRow(s)) || panes.has(paneKey(s.surface_id, sk))) continue;
          // !w.pending — 런칭 중 placeholder(socket 미정)에는 입양 금지(타 데몬 surface 오입양 차단).
          // ★G4(2026-09-17 10라운드 · opus 9R minor): `!w.deleting` — **삭제 중**(stop 을 기다리는) 탭에도 입양
          //   금지. F3 이 splice 를 stop 뒤로 미뤘으므로 그 탭은 최대 T_STOP(그룹 삭제는 N×T_STOP) 동안 목록에
          //   남는다. 그 창에서 죽어 가는 부서의 잔여 role surface 를 입양하면, 탭이 곧 splice 될 때 삭제 경로는
          //   **stop 이전에 수집한 sid** 만 회수하므로(collectSids(ws.tree)) 방금 붙은 pane 런타임이 회수 대상에서
          //   빠진다 — WebSocket·xterm 이 화면 없이 살아남는다(입양 1건당 런타임 1건 누수).
          // ★P17: `held` = every tab that may hold the sid (seat tabs too); `adoptable` = where an ordinary row may land (ordinary tabs only).
          const held = () =>
            workspaces.filter((w) => !w.pending && !w.deleting && (w.socket ?? undefined) === (sk ?? undefined));
          const adoptable = () => held().filter((w) => !w.seat);
          const before = adoptable();
          if (!before.length || held().some((w) => collectSids(w.tree).includes(s.surface_id))) continue;
          setRoleDot(await makePane(s.surface_id, s.title, sk), s.role, deadReason(s)); // 입양 즉시 역할 점 채색(다음 틱 대기 없이 · ★F-01 같은 렌더러 — 관측이 없으면 '모름')
          // 계획은 makePane 의 await **뒤에** 짠다 — 그 사이 다른 경로(종료 이벤트·사용자)가 트리를 바꿨어도 옛 트리로
          // 덮지 않게(종전 코드도 await 뒤의 ws.tree 에 붙였다). adoptSeat 는 전역 함수 — 어떤 실패도 종전 오른쪽 부착.
          const cands = adoptable();
          const codex = isCodexRow(s); // ★P17: a Codex row is not in the shared split — it gets its own seat tab
          const plan = codex ? null : adoptSeat(cands, sk, s.surface_id, s.role, roleOf);
          if (!plan && !(codex && cands.length)) {
            destroyPaneRuntime(s.surface_id, sk); // 그 사이 붙일 탭이 사라졌다 — 화면 밖 고아 런타임을 남기지 않는다
            continue;
          }
          if (plan) {
            cands[plan.idx].tree = plan.tree;
            ordinaryAdopted = true;
            if (plan.boundHole != null) holeUntil.delete(paneKey(plan.boundHole, sk));
          } else {
            changedSeatTabs.add(placeCodexSeat(sk, s.surface_id, s.role, s.title));
          }
          adopted = true;
        }
        // ★P17 U1: a pane that turned Codex after it was attached (a late agent label, codex typed in an open shell) moves to its seat tab
        //   now: only panes that have a runtime (a pure tree edit, no new pane); anything moved is drawn by the normal render.
        if (extractCodexToSeatTabs(new Map([[sk, r.surfaces.filter((s) => panes.has(paneKey(s.surface_id, sk)))]]))) adoptedWs = true;
        // ★U2 구멍 위생 — 역할 하나에 칸 하나(산 칸이 있으면 그 역할 구멍 제거 · 중복 · 상한). 실패해도 입양은 끝났다.
        try {
          const same = workspaces.filter((w) => (w.socket ?? undefined) === (sk ?? undefined));
          const tidy = tidyHoles(
            same.map((w) => w.tree),
            roleOf,
          );
          same.forEach((w, i) => {
            if (w.tree !== tidy[i]) {
              w.tree = tidy[i];
              adoptedWs = true;
            }
          });
        } catch {
          /* 위생만 건너뛴다 */
        }
      } catch {
        /* 이 소켓만 이번 틱을 건너뛴다(다른 데몬의 입양은 계속된다) */
      }
    }
    // ★U2: 보류 기한이 지난 구멍은 **화면에서만** 접는다(기억은 트리에 남아 늦게 온 역할도 그 칸으로). 접히면서
    //   생긴 쏠림은 비수동 탭에서 편다. 결속·위생으로 사라진 구멍의 기한은 먼저 치운다(헛 재렌더 방지).
    pruneHoleUntil();
    const nowMs = Date.now();
    let expired = false;
    for (const [k, until] of holeUntil) {
      if (until <= nowMs) {
        holeUntil.delete(k);
        expired = true;
      }
    }
    if (expired) {
      reanchorAuto(null);
      adoptedWs = true;
    }
    if (adopted || adoptedWs) {
      // Selection can change while the tick awaits a list or terminal. Compare the changed
      // seat tabs with the tab now on screen so a hidden arrival does not detach its terminal.
      const active = workspaces[activeWs];
      const hiddenOnly = adopted && !ordinaryAdopted && !adoptedWs && active && !changedSeatTabs.has(active.id);
      if (hiddenOnly) {
        renderWsTabs();
        saveLayout();
      } else render();
      // ★0.14.41(리뷰1 #6): 입양한 pane 의 신호를 다음 폴링까지 기다리지 않는다(회색 '?미확인' 깜빡임 차단 · in-flight 가드).
      if (adopted) void refreshSidebarStatus().catch(() => {});
      if (!hiddenOnly) {
        // 자동입양으로 pane이 생긴 활성 ws에 유효 포커스가 없으면 그 첫 pane에 포커스(포커스 회수, 탈취 아님).
        // 안 A: 부서 master 첫 등장 시 — 빈 셸이 없으므로 master pane으로 직행한다.
        const aSids = collectSids(current()?.tree ?? null);
        if (aSids.length && (focusedSid == null || !aSids.includes(focusedSid))) setFocus(aSids[0]);
      }
    } else if (roleMemoChanged) {
      saveLayout(); // ★U2: 역할 기억만 바뀐 틱 — 그리지 않고 저장만(layoutLoaded 게이트 통과)
    }
  } catch {
    /* 데몬 일시 미응답은 다음 틱에 */
  } finally {
    refreshing = false;
  }
  // ★(0.14.41 · U18) 폴더별 고정 토스트 — 새 좌석이 있을 때만 띄운다(3초마다 같은 id 재표시 금지 ·
  //   TTL 무한 연장 금지). 순수 판정이라 throw 가 없지만, 표시 실패가 루프를 멈추지 않게 가둔다.
  try {
    const step = cwdBlockedNotices(cwdBlockedSeen, blockedTick);
    cwdBlockedSeen = step.seen;
    for (const n of step.notices) stickyToast(n.id, "health", n.title, n.detail, () => openPrivacySettings(n.target));
  } catch {
    /* 안내 실패는 무음 — 다음 새 좌석에서 다시 시도한다 */
  }
  // ★0.14.43(GU): 방금 만든 팀의 팀원 부팅 안내 — 값(열쇠)이 바뀐 틱에만 갱신한다(새 타이머 0 · 이 3초 틱을 그대로 쓴다). 표시 전용이라 실패해도 루프는 멈추지 않는다.
  //   ★R1F-UB(S4 B1): 완료 판정은 이 틱이 받은 그 팀 소켓의 좌석 목록(seatRolesTick)의 역할이다 — 편성 결과 feed 는 본부 데몬으로 가서 부서 탭과 대응시킬 수 없다.
  try {
    checkDeptFormationNotices(seatRolesTick);
  } catch {
    /* 안내 실패는 무음 — 다음 틱에서 다시 점검한다 */
  }
  updateFtRoot(); // cd 추적 — 파일 트리 루트도 따라간다
}
setInterval(refreshPaneTitles, 3000);

// 2-click 삭제 확인의 armed 상태 아이콘 — 이모지(🗑)는 컬러 글리프라 CSS 틴트 불가, 인라인 SVG 사용
const TRASH_SVG =
  '<svg viewBox="0 0 24 24"><path d="M9 3h6l1 1h4v2H4V4h4l1-1zM6 8h12l-1 13a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2L6 8z"/></svg>';

async function makePane(sid: number, title: string, socket?: string): Promise<PaneRuntime> {
  // 멱등 보장 — 같은 (소켓,surface)에 pane 런타임·리스너가 이중 생성되지 않게
  const existing = panes.get(paneKey(sid, socket));
  if (existing) return existing;
  const el = document.createElement("div");
  el.className = "pane";
  el.dataset.sid = String(sid); // 드래그 드롭존 탐색용
  const header = document.createElement("div");
  header.className = "pane-title";
  header.addEventListener("mousedown", (e) => {
    if (e.button !== 0 || titleEl.isContentEditable) return;
    if ((e.target as HTMLElement).classList?.contains("pane-close")) return;
    startPaneDrag(e, sid);
  });
  // 역할 신호 점(오너 요청 2026-07-12): Control Center의 깜박이 점을 제목 앞에 — 역할색 구별.
  // 색·표시 여부는 refreshPaneTitles(3초 주기)의 setRoleDot이 채운다(생성 시점엔 role 미상 → 숨김).
  const roleEl = document.createElement("span");
  roleEl.className = "pane-role-dot";
  roleEl.style.display = "none";
  const titleEl = document.createElement("span");
  titleEl.className = "pane-title-text";
  titleEl.textContent = paneTitle(sid, title); // ★WP13 번호는 첫 칠에서부터 · 중복 표시는 다음 갱신 틱에서
  titleEl.dataset.stored = title ?? ""; // ★WP13·R1 이름 변경이 **보이는 글자**(번호·중복 표시 포함)를 저장하지 않게 원값을 끼워 둔다
  const usageEl = document.createElement("span");
  usageEl.className = "pane-usage";
  // 배지 위 mousedown이 pane 드래그로 번지지 않게 — tooltip(hover) 확인 중 오발 방지
  usageEl.addEventListener("mousedown", (e) => e.stopPropagation());
  const closeBtn = document.createElement("span");
  closeBtn.className = "pane-close";
  closeBtn.textContent = "×";
  closeBtn.title = "surface 닫기 (셸 종료)";
  closeBtn.addEventListener("click", async () => {
    // WKWebView에서 confirm()은 무동작 — ws 탭과 동일한 2-click 확인 패턴
    if (closeBtn.dataset.arm !== "1") {
      closeBtn.dataset.arm = "1";
      closeBtn.innerHTML = TRASH_SVG;
      closeBtn.classList.add("close-armed");
      closeBtn.title = "한 번 더 누르면 삭제";
      setTimeout(() => {
        closeBtn.dataset.arm = "";
        closeBtn.textContent = "×";
        closeBtn.classList.remove("close-armed");
        closeBtn.title = "surface 닫기 (셸 종료)";
      }, 2500);
      return;
    }
    try {
      await closePane(sid, socket);
    } catch (e) {
      toast("watchdog", "pane 종료 실패", String(e).slice(0, 300));
      return;
    }
    render();
  });
  header.append(roleEl, titleEl, usageEl, closeBtn);
  header.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    showCtxMenu(e.clientX, e.clientY, [
      {
        label: "이름 변경",
        action: () => {
          titleEl.contentEditable = "true";
          // ★WP13·R1: 편집은 **저장된 제목**에서 출발한다. 표시 문자열에는 `[381] ` 접두와 ` (2)` 중복 표시,
          //   종료 pane 의 ` [exited]` 가 섞여 있어 그대로 커밋하면 그것들이 데몬 제목으로 들어가고 다음 렌더가
          //   `[381] [381] … (2) (2)` 가 된다(표시 전용 약속이 편집 경로로 깨진다).
          titleEl.textContent = titleEl.dataset.stored ?? "";
          titleEl.focus();
          window.getSelection()?.selectAllChildren(titleEl);
          const onKey = (ke: KeyboardEvent) => {
            if (ke.key === "Enter") {
              ke.preventDefault();
              titleEl.blur();
            }
          };
          const commit = () => {
            titleEl.removeEventListener("keydown", onKey); // rename마다 리스너 누적 방지
            titleEl.contentEditable = "false";
            const name = (titleEl.textContent || "").trim();
            // 빈 이름 = 자동 제목(경로)으로 복귀 — 데몬에 ""를 저장하면 isAutoTitle이 잡는다
            invoke("rename_surface", { socket, surfaceId: sid, title: name })
              .catch(() => {})
              .then(() => refreshPaneTitles());
          };
          titleEl.addEventListener("blur", commit, { once: true });
          titleEl.addEventListener("keydown", onKey);
        },
      },
    ]);
  });
  const termHost = document.createElement("div");
  termHost.className = "term-host";
  el.append(header, termHost);

  const term = new Terminal({
    // create_surface(아래 newSurface, rows:35/cols:120)로 띄운 PTY와 초기 폭을 일치시킨다.
    // 불일치(xterm 기본 80 < PTY 120) 시 zsh promptsp의 EOL 마커(반전 %)+(cols-1)공백이
    // 80폭에서 wrap돼 첫 줄(0,0)에 고립 표시된다. fit.fit()은 첫 프롬프트 뒤라 소급 정정 안 됨.
    cols: 120,
    rows: 35,
    // 폰트: 기본 스택(Latin 등폭을 CJK보다 앞에 — 셀 폭 측정 왜곡 방지)·선택 폰트 합성 = appearance.ts.
    fontFamily: composeFontFamily(fontFace),
    fontSize,
    // 배경 테마: 하드코딩 리터럴 대신 현재 색 상태 참조 — 새 pane도 커스텀 색으로 생성된다.
    theme: { background: currentBg(), foreground: readableForeground(currentBg()) },
    scrollback: 5000,
    // ★복사 불가 수리(2026-08 현장 제보): Claude Code TUI가 마우스 트래킹을 켜면 xterm은
    // 선택(selection)을 끄고, mac에서 강제 선택의 유일한 통로가 Option+드래그 && 이 옵션이다
    // (xterm SelectionService.shouldForceSelection — mac은 shift가 아니라 alt 경로).
    // 미설정이면 마우스 트래킹 중 어떤 조합으로도 드래그 선택·복사가 불가능했다.
    // 트레이드오프(의도된 결정): 이 옵션은 Option+클릭 커서 이동(altClickMovesCursor)을 mac
    // 전역에서 비활성화한다 — 스크롤백 복사 복구가 커서 점프보다 우선한다(오너 버그 수정 지시).
    macOptionClickForcesSelection: true,
  });
  const fit = withColumnFloor(new FitAddon());
  term.loadAddon(fit);
  term.open(termHost);

  // ── 출력 따라가기(바닥 고정) ──
  // xterm은 뷰포트가 정확히 바닥일 때만 새 출력을 따라간다 — 초기 크기(120x35)→fit 리플로우,
  // attach 스냅샷 재생, pane 분할 리사이즈로 한 번 바닥에서 어긋나면 이후 출력이 스크롤백으로만
  // 쌓여 하단 프롬프트 입력줄이 가려진다(수동 스크롤 강요). 출력 write 완료·리사이즈 후 바닥으로
  // 스냅하고, 사용자가 휠로 위로 올리면 해제(히스토리 읽기 보호), 바닥 복귀·키 입력 시 재고정.
  let follow = true;
  const atBottom = () => {
    const b = term.buffer.active;
    return b.viewportY >= b.baseY;
  };
  const snapToBottom = () => {
    if (follow && !atBottom()) term.scrollToBottom();
  };
  // ★B-230(0.14.52 · U · FT-6): 폭이 바뀌는 리플로우에서 xterm 은 화면 위치를 **절대 행 번호**(viewportY)로 남긴다 — 줄이 두 행으로 접히면
  //   같은 행 번호가 훨씬 오래된 글을 가리킨다(실측: L0646 을 읽다 분할 한 번에 L0324 · 휠 없음). 위를 읽는 중(follow=false)이면 화면 맨 위
  //   **논리 줄**(접힘을 푼 한 줄)의 첫 행에 마커를 꽂고, 리플로우 뒤 그 줄로 돌아간다 — 마커는 xterm 이 리플로우·잘림 때 함께 옮긴다(잘려
  //   나가 폐기됐으면 손대지 않는다). 바닥 고정(follow=true)은 종전대로 fitPane 의 snapToBottom 몫이고, 대체 화면은 앱이 제 역사를 가지므로 건드리지 않는다.
  const keepReadingLine = (change: () => void) => {
    const b = term.buffer.active;
    if (follow || b.type !== "normal") return change();
    let top = b.viewportY;
    while (top > 0 && b.getLine(top)?.isWrapped) top--;
    const cols = term.cols;
    const marker = term.registerMarker(top - (b.baseY + b.cursorY));
    try {
      change();
    } finally {
      if (term.cols !== cols && !marker.isDisposed && marker.line >= 0) term.scrollToLine(marker.line);
      marker.dispose();
    }
  };
  termHost.addEventListener(
    "wheel",
    (e: WheelEvent) => {
      // 위로 스크롤 = 즉시 해제 — rAF 판정까지 기다리면 스트리밍 중 write 스냅이 먼저 끌어내려
      // 사용자가 위로 못 올라가는 경주가 생긴다. 실제 위치 판정은 xterm이 휠을 처리한 뒤(rAF).
      if (e.deltaY < 0) follow = false;
      requestAnimationFrame(() => {
        follow = atBottom();
      });
    },
    { passive: true },
  );

  // MINCOLS: sideways over a pane with a hidden part moves the pane. xterm must not see that turn: it cancels every turn while a
  // full-screen program has the mouse, and the hidden part could not be reached.
  termHost.addEventListener(
    "wheel",
    (e: WheelEvent) => {
      if (sidewaysWheel(e) && termHost.scrollWidth > termHost.clientWidth) e.stopPropagation();
    },
    { capture: true, passive: true },
  );

  // WKWebView IME(한글 등 CJK) 조합 가드: 조합 중 keydown(keyCode 229/isComposing)을
  // xterm이 일반 키로 처리하면 자모가 분리 입력된다 — 조합 완성분만 onData로 흐르게 차단.
  term.attachCustomKeyEventHandler((e) => {
    if (e.isComposing || e.keyCode === 229) return false;
    // ★붙여넣기(F2): Ctrl/Cmd+V·Ctrl+Shift+V 를 xterm이 \x16(literal)로 삼키지 않게 false 반환 →
    // 브라우저 네이티브 paste 이벤트가 발화되고 아래 paste 리스너가 클립보드를 PTY로 보낸다.
    // (WebView2에서 xterm 기본 붙여넣기가 안 먹던 문제 — permission 불요의 clipboardData 경로.)
    if ((e.ctrlKey || e.metaKey) && (e.key === "v" || e.key === "V")) return false;
    // ★Shift+Enter = 줄바꿈(오너 요청 2026-07-12): Option/Alt+Enter가 보내는 것과 동일한
    // 바이트(ESC+CR)를 PTY로 전송 — claude 등 CLI가 meta-Enter로 해석해 프롬프트에 개행 삽입.
    // mac·Windows 공통(플랫폼 분기 불요). keydown에서만 전송하고 keypress/keyup은 흡수해 이중 전송 방지.
    if (e.key === "Enter" && e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey) {
      if (e.type === "keydown") {
        // IME 잔여 pending(WKWebView 자모 버퍼)을 개행보다 먼저 확정 — 리듀서 우회 직송이면
        // ta keydown flush 리스너가 이 핸들러 '뒤'에 돌아 자모가 개행 뒤로 밀린다(순서 역전).
        // onData 경로의 flush("onData") 선행과 동일한 순서 보장. 뒤따르는 ta keydown 리스너의
        // 같은 keydown 재디스패치는 pending이 비어 no-op(디버그 계측만 중복).
        applyIme({ kind: "keydown", keyCode: e.keyCode, key: e.key });
        sendRaw("\x1b\r");
      }
      return false;
    }
    return true;
  });

  // 전송 직렬화 체인: 빠른 타자에서 비동기 IPC 호출이 경주하면 도착 순서가 뒤집힌다 —
  // promise 체인으로 같은 pane의 모든 입력을 발사 순서대로 보장한다.
  //
  // ★★불변식(delivery.rs 불변식 ② · 절대 보존): 이 경로는 **사용자가 자판으로 친 실키**
  // (term.onData·붙여넣기·Shift+Enter)다 — 여기에 `machineOrigin` 을 붙이면 오너가 친 문장이
  // 배달 원장에 남아 자기 해시와 매치돼 **기계로 접히고, 임무를 영영 줄 수 없다**(온보딩 사망).
  // UI 가 문자열을 조립해 보내는 호출(전출 지시·launchCmd·restartNode·injectRawToPane)에만
  // 표식을 붙인다. 새 자동 주입을 추가할 때 이 구분을 지키는 것이 R5 봉합의 유일한 전제다.
  let sendChain: Promise<unknown> = Promise.resolve();

  // ── 전송 실패 표면화(무음 삼킴 금지 · W-3) ─────────────────────────────────────
  // ★고친 결함: 종전 `.catch(() => {})` 는 데몬의 acl_denied·process_exited·write_stalled·
  //   write_failed(소켓/writer 절단)를 **전부 무음 처리**했다. 그래서 cso·worker pane 이 입력을
  //   전혀 받지 못하는 실제 결함이 "키를 쳐도 아무 일이 없다"로만 나타나고 화면에도 알람 이력에도
  //   흔적이 0이라, 사용자는 물론 조사팀조차 원인을 볼 수 없었다. 대조군 injectRawToPane(아래
  //   injectRawToPane 정의)은 같은 invoke("send_input") 실패를 토스트한다 — 그 형태를 따른다.
  // ★catch 는 반드시 유지한다(제거 금지): sendChain 은 pane 수명 전체를 잇는 **단일 promise
  //   체인**이라 거부가 체인에 남으면 이후 모든 then 이 건너뛰어져 그 pane 의 입력이 영구히 죽는다.
  //   ∴ 이 수리는 '삼킴 제거'가 아니라 '삼키던 자리에서 표면화'다.
  // ★토스트 폭주 방지(빠른 타자에서 매 키가 실패하면 초당 수십 건): ①sticky 토스트 id 를 pane
  //   당 하나로 고정 — stickyToast 는 같은 id 재호출 시 엘리먼트를 재사용하고 TTL 만 리셋하므로
  //   화면에는 언제나 한 줄만 남는다 ②표시 간격을 쿨다운(3초)으로 **무조건** 제한하고, 그 창의
  //   실패는 건수로 합산해 1회만 낸다.
  //   ★쿨다운에 예외를 두지 않는 이유(적대검증 지적 반영 — 초판 결함): 초판은 '사유가 바뀌면
  //   즉시 표시'라는 예외를 뒀는데, 그러면 **두 사유가 번갈아 오는 순간 가드가 완전히 무력**해진다
  //   (매 실패가 changed=true → wait=0 → 키마다 토스트 = 막겠다던 초당 수십 건이 그대로 재현).
  //   실패 사유가 흔들리는 상황은 드물지 않다(예: 절단 직후 write_failed 와 process_exited 교대).
  //   ∴ 예외를 없애고 대신 **정보는 지연될 뿐 소실되지 않게** 한다: 창 안에 새 사유가 오면 표시할
  //   사유를 최신 것으로 갈아끼우고 예약된 flush 를 그대로 두므로, 최대 3초 뒤 최신 사유가 뜬다.
  //   (첫 실패는 sendFailShownAt=0 이라 언제나 wait=0 = 즉시 — 최초 통지 지연은 없다.)
  //   ★건수 의미: '마지막 표시 이후 이 창에서 누적된 전 실패 수'다. 사유가 바뀌어도 리셋하지 않고
  //   이어 세며(표시되는 사유만 최신으로 교체), flush 가 표시 직후 0 으로 되돌린다 — 초판은 flush
  //   에서 리셋하지 않아 (3건)→(60건)→(1200건) 처럼 **단조 증가**했다. 소실되는 정보는 '창 안의
  //   이전 사유 문자열' 하나뿐이고, 창이 최대 3초라 실용상 무해하다.
  //   합산 대기 중인 타이머는 pane 당 최대 1개·최대 3초짜리이고, pane 파기 시 unlisten 배열의
  //   cancelSendFail 이 정리한다(닫힌 pane 의 유령 토스트 차단).
  // ★flush 는 **예외를 밖으로 내보내지 않는다**(try/catch 필수 — 위 '체인 유지' 계약의 짝):
  //   noteSendFail 은 `.catch(...)` 안에서 **동기로** 실행될 수 있고(wait===0 경로), 거기서 예외가
  //   하나라도 새면 catch 의 반환 promise 가 rejected 로 굳어 sendChain 이 영구 거부 = 그 pane 의
  //   입력이 죽는다 — 무음 삼킴을 고치려던 코드가 정확히 그 결함보다 나쁜 결함을 만드는 셈이다.
  //   현재 stickyToast 경로가 실제로 throw 하지는 않지만(#toasts 는 index.html 에 정적으로 존재),
  //   불변식이 **외부 DOM 의 존재**에만 의존하게 두지 않는다.
  // ★사유 표기(정정 2026-09-22): send_input 은 **rpc_full** 경로라 데몬 `error.code` 가
  //   `"{code}: {message}"` 로 UI 까지 온다(src-tauri/src/main.rs send_input · feed_reply 와 같은 형식).
  //   재기동 경로는 restartplan.ts 의 `restartInvokeFailureReason` 이 그 코드를 한국어 처방으로 번역한다.
  //   이 pane 입력 실패 토스트는 분류 없이 **원문 그대로** 보인다 — 데몬 메시지가 이미 자기설명적이기
  //   때문이다("surface process has exited" / "surface input channel full (pane not consuming input)").
  //   ★상한값 3초의 근거(임의 수가 아니다): ①이 창이 곧 표시 상한을 정의한다 — 표시는 창당
  //   1회이므로 **3초에 1회(≈0.33건/초)·pane 당**이 실제 상한이고, 화면에 남는 줄은 아래
  //   sendFailToastId 고정 재사용으로 언제나 1줄이다. ②창은 '합산이 실제로 일어나는' 길이여야
  //   한다: 빠른 타자·키 자동반복은 초당 수십 건까지 가므로 3초면 그 수십~수백 건이 1줄로
  //   접힌다(창이 100~200ms 면 접히는 게 거의 없어 가드가 사실상 없는 것과 같다).
  //   ③창은 sticky 토스트 수명(STICKY_TTL_MS=60초,
  //   toastttl.ts)보다 훨씬 짧아야 한다 — 창이 TTL 에 가까우면 갱신 전에 토스트가 만료돼
  //   "실패가 이어지는데 화면은 비어 있는" 구간이 생긴다. 3초는 ②와 ③ 사이에서 넉넉히 안전하다.
  const SEND_FAIL_COOLDOWN_MS = 3000;
  const sendFailToastId = `send-fail-${socket ?? ""}-${sid}`;
  let sendFailReason = "";
  let sendFailCount = 0;
  let sendFailShownAt = 0;
  let sendFailTimer: number | undefined;
  const flushSendFail = () => {
    sendFailTimer = undefined;
    sendFailShownAt = Date.now();
    const n = sendFailCount > 1 ? ` (${sendFailCount}건)` : "";
    const reason = sendFailReason;
    sendFailCount = 0; // 표시했으므로 창을 닫는다 — 미리셋 시 라벨이 단조 증가한다.
    try {
      const label = titleEl.textContent || `surface ${sid}`;
      stickyToast(sendFailToastId, "health", `입력 전송 실패${n}`, `${label} — ${reason}`);
    } catch (err) {
      // 표시 실패는 여기서 끝낸다 — 밖으로 새면 sendChain 이 영구 거부로 굳는다(위 계약).
      // 무음 삼킴은 아니다: 최후 폴백으로 콘솔에 남긴다. 그 콘솔 호출조차 실패할 수 있으므로
      // (WebView 확장·후킹이 console 을 갈아끼운 경우) 한 겹 더 감싸 침묵으로 끝낸다.
      // ※정직 표기: 릴리스 빌드에는 devtools 가 없어 이 줄은 개발 빌드에서만 읽힌다. 그래도
      //   토스트 경로가 통째로 깨졌을 때 남는 유일한 흔적이라 둔다(사용자 통지 수단은 아니다).
      try {
        console.error("[send-fail] 토스트 표시 실패", err);
      } catch {
        /* 최후 폴백의 폴백 — 여기서는 아무것도 하지 않는다(계약: 절대 throw 금지). */
      }
    }
  };
  const noteSendFail = (e: unknown) => {
    try {
      sendFailReason = String(e); // 표시할 사유는 언제나 최신 것(창 안 교체 — 지연될 뿐 미소실)
      sendFailCount++;
      // 마지막 표시로부터 쿨다운이 찰 때까지 합산한다(예외 없음 — 위 폭주 가드 근거).
      // ★Math.min 상한: Date.now() 는 단조가 아니다(NTP 보정·수동 시계 변경으로 뒤로 뛴다).
      //   그러면 sendFailShownAt 이 미래가 되어 wait 이 쿨다운을 훨씬 넘고, 토스트가 그 차이만큼
      //   (최악 수 시간) 지연되는 기아가 생긴다. 대기는 어떤 경우에도 창 길이를 넘지 않는다.
      const wait = Math.min(
        SEND_FAIL_COOLDOWN_MS,
        Math.max(0, SEND_FAIL_COOLDOWN_MS - (Date.now() - sendFailShownAt)),
      );
      if (wait === 0) {
        if (sendFailTimer !== undefined) {
          clearTimeout(sendFailTimer);
          sendFailTimer = undefined;
        }
        flushSendFail();
      } else if (sendFailTimer === undefined) {
        // 이미 예약돼 있으면 재예약하지 않는다 — 재예약은 실패가 이어지는 동안 경계를 계속
        // 뒤로 밀어 토스트가 **영영 안 뜨는** 기아를 만든다(초판의 clearTimeout+재예약 결함).
        sendFailTimer = window.setTimeout(flushSendFail, wait);
      }
    } catch (err) {
      // 상동 — 표면화 실패가 입력 경로를 죽이는 일은 없어야 한다.
      // (여기까지 오는 경로 예: String(e) 가 toString 이 던지는 객체를 받는 경우.)
      try {
        console.error("[send-fail] 실패 기록 실패", err);
      } catch {
        /* 최후 폴백의 폴백 — 아무것도 하지 않는다(계약: 절대 throw 금지). */
      }
    }
  };
  // ★거부 0 증명 — sendChain 이 rejected 로 굳는 경로가 없음을 코드로 확인한 결과(실측):
  //  ⓐ sendChain 이 코드에 등장하는 곳은 셋뿐이다 — 선언(`= Promise.resolve()`), 아래 sendRaw 의
  //    대입(`.then(() => invoke(...)).catch(noteSendFail)`), 그리고 그 `return sendChain`.
  //    ∴ 체인에 붙는 핸들러는 그 then·catch 한 쌍이 전부다(pane 클로저 밖으로 새지 않는다).
  //  ⓑ then 콜백의 동기 예외와 invoke 의 거부는 **바로 뒤 catch** 가 전부 받는다.
  //  ⓒ 그 catch 핸들러(noteSendFail)는 본문 전체가 try/catch 안이고, 내부에서 부르는
  //    flushSendFail 도 마찬가지이며, 두 catch 의 폴백(console)도 다시 try/catch 다.
  //    ∴ noteSendFail 은 throw 하지 않는다. 또 아무것도 반환하지 않으므로(undefined)
  //    catch 가 만드는 promise 는 thenable 흡수 없이 **항상 이행**된다.
  //  ⓓ ∴ 매 sendRaw 가 새로 대입하는 sendChain 은 언제나 fulfilled 로 정착한다 —
  //    이후 then 이 건너뛰어져 pane 입력이 죽는 경로는 0이다.
  //  ⓔ 반환값도 안전하다: sendRaw 의 호출자(onData 경로 · 초기 "\x1b\r" 전송)는 반환 promise 에
  //    핸들러를 달지 않으며, 달더라도 ⓓ에 의해 거부가 오지 않는다(unhandledrejection 0).
  // pane 파기 훅(unlisten 배열에 실어 destroyPaneRuntime 이 호출) — 대기 중 토스트 취소.
  const cancelSendFail = () => {
    if (sendFailTimer !== undefined) clearTimeout(sendFailTimer);
    sendFailTimer = undefined;
  };

  const sendRaw = (data: string) => {
    follow = true; // 입력 = 프롬프트 사용 의사 — 바닥 고정 재개(xterm scrollOnUserInput과 정합)
    sendChain = sendChain
      .then(() => invoke("send_input", { socket, surfaceId: sid, data }))
      .catch(noteSendFail); // 체인 유지(위 계약) + 실패를 사용자에게 보이게 한다
    return sendChain;
  };

  // ── 붙여넣기(clipboard → PTY) — WebView2/모든 플랫폼 ──
  // permission 불요: paste 이벤트의 clipboardData를 동기로 읽는다(navigator.clipboard 권한·Tauri 플러그인 불요).
  // capture(true)+preventDefault+stopPropagation 로 xterm 기본 paste 핸들러의 이중 처리·textarea 삽입을 차단하고,
  // term.paste()로 넘겨 bracketed-paste(멀티라인 자동실행 방지)·줄바꿈 정규화를 보존한 뒤 onData→sendRaw로 흐르게 한다.
  term.textarea?.addEventListener(
    "paste",
    (e: ClipboardEvent) => {
      const text = e.clipboardData?.getData("text") ?? "";
      e.preventDefault();
      e.stopPropagation();
      if (text) {
        term.paste(text);
        return;
      }
      // ★이미지 붙여넣기(F): 텍스트가 없고 클립보드에 이미지 파일이 있으면 임시 파일로 저장한 뒤
      // 그 경로를 셸 인용해 PTY로 타이핑한다(iTerm2 동작 — claude CLI 등이 경로로 이미지를 받게).
      // items·getAsFile·type은 이벤트 동안만 유효하므로 동기로 읽고, 파일 바이트만 비동기로 처리한다.
      const item = Array.from(e.clipboardData?.items ?? []).find(
        (it) => it.kind === "file" && it.type.startsWith("image/"),
      );
      const file = item?.getAsFile();
      if (!item || !file) return;
      const mime = item.type;
      file
        .arrayBuffer()
        .then((buf) =>
          invoke("save_pasted_image", {
            dataB64: bytesToB64(new Uint8Array(buf)),
            ext: imageExtFromMime(mime),
          }),
        )
        .then((path) => {
          const isWin = /Windows/i.test(navigator.userAgent);
          term.paste(shellQuote(path as string, isWin) + " ");
        })
        .catch((err) => toast("health", "이미지 붙여넣기 실패", String(err)));
    },
    true,
  );

  // ── WKWebView 한글 IME 조합 상태 머신 (판단 로직 = ime.ts 순수 리듀서 imeStep) ──
  // WKWebView는 표준 composition 없이 음절 첫 자모를 insertText로 커밋하거나(자모 유출), 혼성 프로필에선
  // 첫 자모를 insertText로 커밋한 뒤 나머지 조합을 표준 composition 이벤트로 진행한다.
  // 자모 pending, 병합 커밋, 음절 확정 flush, 조합 흡수 자모 폐기(drop) 판단은 ime.ts 리듀서가 하고,
  // 여기서는 DOM 이벤트를 리듀서에 배선만 한다. 계측: localStorage.cysImeDebug="1" 또는 파일
  // 게이트(~/.cys/ime-debug)/CYS_IME_DEBUG=1 시 이벤트 시퀀스를 log_ime로 기록(유실 경로를
  // 결정론으로 확정하는 채널 — 릴리스 빌드엔 devtools가 없어 파일 게이트가 최종 사용자 진단 경로). 평시 비용 0.
  let imeDbg = localStorage.getItem("cysImeDebug") === "1";
  if (!imeDbg) invoke("ime_debug_enabled").then((v) => { imeDbg = v === true; }).catch(() => {});
  const dbg = (line: string) => {
    if (imeDbg) invoke("log_ime", { line: `[s${sid}] ${line}` }).catch(() => {});
  };
  let imeState = initialImeState();
  const applyIme = (event: ImeEvent) => {
    const { state, actions } = imeStep(imeState, event);
    imeState = state;
    for (const a of actions) {
      if ("send" in a) sendRaw(a.send);
      else dbg(a.debug);
    }
  };

  // ★프로필 D 유출 감지(cys-neo, macOS 26.5.1 WKWebView): xterm의 Terminal._inputEvent가
  // inputType==='insertText'인 조합 첫 자모를 triggerDataEvent로 onData에 그대로 흘려보낸다
  // (음절 첫 자모 유출 = 이중 전송). 아래 WKWebView input 경로가 그 자모를 pending에 버퍼·확정하므로
  // 이 onData는 중복이다. 'input'(한글 insertText) 디스패치 중에 동기로 발화한 onData만 중복으로
  // 표시하기 위해, 부모 노드의 캡처 리스너로 유출 대상 자모를 기록한다(캡처 단계는 textarea 자체
  // 리스너 — xterm _inputEvent 포함 — 보다 먼저 실행되므로 유출 시점을 정확히 포착).
  let insertLeak: string | null = null;

  // ★앱 마우스 킬스위치 판독(새 pane부터 · 앱이 마우스를 갖는다 — 입·출력 양측 우회):
  // localStorage.cysAllowAppMouse="1"(devtools 있는 빌드용) 또는 ~/.cys/allow-app-mouse 파일 /
  // CYS_ALLOW_APP_MOUSE=1(릴리스 빌드용 — devtools 부재로 localStorage 설정 수단이 없다.
  // ime_debug 게이트와 동형). ★아래 onData 클로저가 참조하므로 등록 **앞**에서 정의한다 —
  // 뒤에 두면 attach await 구간의 입력이 TDZ ReferenceError 로 죽는다.
  const lsAllowAppMouse = localStorage.getItem("cysAllowAppMouse") === "1";

  // ★Windows 휠 가드 롤백 게이트 판독(새 pane부터 · 라이브 재판독 금지 — allowAppMouse와 동형):
  // localStorage.cysWinWheelGuardOff="1"(devtools 있는 빌드용) 또는 ~/.cys/win-wheel-guard-off 파일 /
  // CYS_WIN_WHEEL_GUARD_OFF=1(릴리스 빌드용 — devtools 부재로 localStorage 설정 수단이 없다.
  // Tauri 커맨드 win_wheel_guard_disabled · ime_debug/app_mouse 게이트와 동형). true면 아래 Windows
  // 휠 억제 핸들러를 **등록하지 않는다** = 종전(방향키 합성) 동작으로 즉시 복귀.
  // ★기존 allow-app-mouse 킬스위치를 이 롤백 용도로 재사용하면 안 된다 — 그것은 입·출력 양측을
  //   열어 Windows ConPTY 결함 1호(마우스 보고가 리터럴로 무한 타이핑)를 되살린다. 그래서 '출력측
  //   휠 억제만' 끄는 전용 게이트를 따로 둔다.
  // ★위치: allowAppMouse와 같은 자리(term.onData 등록 **앞**)다 — 뒤에 두면 attach await 구간에
  //   도착한 입력이 TDZ ReferenceError로 죽는다(바로 위 킬스위치 주석의 함정과 같은 이유).
  // ★IS_WINDOWS 단락평가: 이 값은 아래 Windows 분기에서만 소비된다. mac에서 invoke 왕복을 한 번
  //   더 태우면 pane attach가 그만큼 늦어지므로 조회 자체를 건너뛴다(mac에서는 항상 false이고,
  //   mac 경로는 이 값을 읽지 않는다 — 읽는 코드를 새로 만들지 말 것).
  const lsWinWheelGuardOff = localStorage.getItem("cysWinWheelGuardOff") === "1";

  // ★두 게이트 조회는 **병렬**이다(적대검증 2R note — 앵커 ④ 인접 결함 봉인). 직렬 await 두
  //   번이면 term.onData 등록 전 공백이 왕복 2회분으로 넓어지고, 그 창에 도착한 키 입력은
  //   조용히 유실된다(Windows 에서만 늘어나던 증분). 서로 독립이라 순서 의존이 없다.
  // ★단락평가는 보존한다: localStorage 로 이미 켜진 게이트는 invoke 를 아예 발사하지 않고,
  //   win_wheel_guard_disabled 는 IS_WINDOWS 일 때만 발사한다(mac 왕복 0 — 종전과 동일).
  // ★거부 폴백 방향도 종전과 동일하다: `.catch(() => false)` = **가드를 켠 채 유지**
  //   (fail-closed). 커맨드가 미등록인 빌드에서는 invoke 가 reject 되는데, 그때 가드가
  //   꺼지면(=결함 복원) 안 되기 때문이다. ※ 이 커맨드는 UI 와 같은 바이너리에 묶여 나가므로
  //   (ui/dist 임베드) 실제로는 버전 스큐가 생기지 않는다 — 그래도 폴백 방향은 안전측으로 둔다.
  const [beAllowAppMouse, beWinWheelGuardOff] = await Promise.all([
    lsAllowAppMouse ? false : invoke("app_mouse_enabled").catch(() => false),
    IS_WINDOWS && !lsWinWheelGuardOff ? invoke("win_wheel_guard_disabled").catch(() => false) : false,
  ]);
  const allowAppMouse = lsAllowAppMouse || beAllowAppMouse === true;
  const winWheelGuardOff = IS_WINDOWS && (lsWinWheelGuardOff || beWinWheelGuardOff === true);

  term.onData((data) => {
    // ★마우스 보고 필터 (현장 결함 1호 Windows 유출 + 2026-08 macOS 스크롤백 접근 불가).
    // Claude Code TUI가 마우스 트래킹(1003h/1006h)을 켜면 xterm.js가 마우스 보고를 PTY로 보낸다.
    // 판단은 전부 mousefilter.routeOnData(순수 함수·테스트가 고정)에 있고 여기는 실행만 한다:
    //   scroll  → 휠 보고를 PTY 전송 대신 로컬 스크롤로 번역 — **모든 플랫폼**(2026-08 개정:
    //             macOS도 트래킹 중 스크롤백을 읽을 수 있어야 한다. 방향키 시퀀스 주입은 금지 —
    //             의도된 결정. Claude Code의 입력 히스토리를 오염시킨다).
    //   discard → 비-휠 마우스 보고 무음 폐기 — **Windows 한정**(ConPTY가 시퀀스를 깨뜨려 선두
    //             ESC 소실 `[555;98;34M...`가 리터럴로 무한 타이핑되는 결함 1호 차단).
    //             macOS는 비-휠 보고를 forward 유지(앱의 클릭 소비 보존·오폐기=입력 소실 회피).
    //   forward → 마우스 보고가 아니면 바이트 하나 건드리지 않고 아래 IME 경로로 그대로.
    // ★opts(2026-08-12): allowAppMouse=킬스위치(분류 없이 원문 forward — 앱이 마우스를 갖는다는
    //   의미를 입력측까지 관철) · altScreen=대체 화면(스크롤백 없음 — 유출 트래킹의 휠은 로컬
    //   스크롤 no-op 대신 앱 forward/윈도우 폐기). 판단은 전부 routeOnData(테스트 고정)에 있다.
    const route = routeOnData(data, IS_WINDOWS, {
      allowAppMouse,
      altScreen: term.buffer.active.type === "alternate",
    });
    if (route.action === "scroll") {
      term.scrollLines(route.lines);
      return;
    }
    if (route.action === "discard") return;
    // 완성 음절은 그대로 PTY로 — 잔여 pending이 있으면 리듀서가 순서 보존 후 함께 전송(안전장치).
    // Windows 등 비-WKWebView에선 input 핸들러·insertLeak 감지 미배선이라 insertLeak이 항상 null →
    // duplicate=false → 순수 send(data)와 동일(회귀 0). WKWebView에서 insertText 자모 유출만 폐기.
    // route.data는 forward일 때 입력 data와 동일 참조다(mousefilter 계약) — IME 상태머신 무영향.
    applyIme({ kind: "onData", data: route.data, duplicate: insertLeak !== null && route.data === insertLeak });
  });

  // ★F: 위 조합 상태 머신은 macOS WKWebView 전용 우회다. Windows WebView2 등 Chromium 계열은
  // xterm.js 네이티브 composition이 완성 음절을 onData로 정확히 1회 발화하므로, 이 우회를 함께 켜면
  // input 핸들러가 pending에 버퍼한 글자를 리듀서가 보내고 onData의 send(data)가 다시 보내
  // 이중 전송된다("너"->"너너" 전 글자 중복 — Windows 실측).
  // ∴ WKWebView(AppleWebKit, 비-Chromium)에서만 input/keydown/blur/composition 리스너를 붙인다(macOS 회귀 0).
  const _ua = navigator.userAgent;
  const isWKWebView = /AppleWebKit/.test(_ua) && !/Chrome|Chromium|Edg\//.test(_ua);
  if (isWKWebView) {
    const ta = term.textarea;
    if (ta) {
      // ★프로필 D 유출 표식: 'input'(inputType==='insertText' && 한글) 디스패치가 시작될 때
      // insertLeak에 그 자모를 기록하고, 디스패치가 끝나면 해제한다. 부모 노드의 캡처 리스너는
      // textarea 자체 리스너(xterm _inputEvent 캡처 + 아래 리듀서 input 버블)보다 먼저 실행되므로,
      // xterm이 유출 onData를 발화하는 순간 insertLeak이 이미 세팅돼 있어 term.onData가 중복으로
      // 판정할 수 있다. 버블 리스너는 target 리스너 이후(디스패치 종료 시) 실행돼 표식을 해제한다.
      // 자모 유출(insertText)에만 한정 — Space·제어·붙여넣기·비한글·표준 composition onData는 무영향.
      const imeHost = ta.parentElement ?? ta;
      imeHost.addEventListener(
        "input",
        (e) => {
          const ie = e as InputEvent;
          insertLeak = ie.inputType === "insertText" && ie.data && isHangulText(ie.data) ? ie.data : null;
        },
        true, // 캡처 — textarea 리스너보다 먼저
      );
      imeHost.addEventListener("input", () => { insertLeak = null; }); // 버블 — 디스패치 종료 후 해제
      ta.addEventListener("input", (e) => {
        const ie = e as InputEvent;
        applyIme({ kind: "input", inputType: ie.inputType, data: ie.data });
      });
      // 혼성 프로필(C) 방어: 자모 insertText 커밋 후 조합이 표준 composition으로 이어지면
      // 리듀서가 흡수된 자모를 폐기한다. composition 3종 모두 배선(제5 프로필 진단 계측 포함).
      ta.addEventListener("compositionstart", () => applyIme({ kind: "compositionstart" }));
      ta.addEventListener("compositionupdate", () => applyIme({ kind: "compositionupdate" }));
      ta.addEventListener("compositionend", () => applyIme({ kind: "compositionend" }));
      ta.addEventListener("keydown", (e) => {
        // 일반 키(Enter·Space·화살표 등, IME 처리중 229 제외) 직전에 조합 확정(리듀서 flush).
        applyIme({ kind: "keydown", keyCode: e.keyCode, key: e.key });
        // 조합 중이 아닐 때 textarea 잔여 value 정리 (IME value 누적 방지)
        if (e.keyCode !== 229 && !imeState.pending && ta.value.length > 64) {
          (ta as HTMLTextAreaElement).value = "";
        }
      });
      ta.addEventListener("blur", () => applyIme({ kind: "blur" }));
    }
  }
  el.addEventListener("mousedown", () => setFocus(sid));
  term.textarea?.addEventListener("focus", () => setFocus(sid));

  // attach 먼저 — 백엔드가 (소켓 slug, surface_id) 이벤트명을 만들어 반환한다(단일 진실, UI 재계산 금지).
  const ev = (await invoke("attach_surface", { socket, surfaceId: sid })) as {
    output_event: string;
    exited_event: string;
  };
  const outStamp = { t: 0 }; // 마지막 출력 시각 — rt.lastOutputAt(스트리밍 가드)의 원천
  // ★마우스 트래킹 스트리핑+정합기(스펙 D4 · trackfilter.ts 계약 주석 참조): 앱의 DECSET
  // 1003h/1006h 류가 xterm 에 닿지 않게 걷어내 휠 스크롤·일반 드래그 선택·복사를 기본 동작으로
  // 복원하고, mac 은 alt 화면 구간만 장부 재생 주입으로 앱에 마우스를 돌려준다(fullscreen 휠
  // →프롬프트 히스토리 오염 봉인). pane 수명 전체 단일 인스턴스 — 스냅샷 재생과 라이브
  // 스트림이 같은 필터를 지난다. os·롤백 스위치는 pane 생성 시 캡처(라이브 재판독 금지 —
  // 수명 중 토글 시 필터/휠 억제 상태 분열. allowAppMouse 킬스위치와 동형 계약).
  // 킬스위치 allowAppMouse 는 onData 등록 앞(insertLeak 아래)에서 판독했다 — 여기서는 소비만.
  // 롤백 스위치 cysMouseReconcilerOff="1" = 정합기 전체 비활성(win 비활성 코드 경로 재사용).
  const reconcile = localStorage.getItem("cysMouseReconcilerOff") !== "1";
  const trackFilter = new MouseTrackingFilter({ os: IS_WINDOWS ? "win" : "mac", reconcile });
  // ★휠 억제 — OS로 **배타 분기**한다(mac=shouldSuppressWheel · Windows=shouldSuppressWheelWin).
  // (mac·스펙 D4) [alt buffer ∧ 장부 트래킹 요청 ∧ xterm 트래킹 미진입]이면 휠을 소비한다
  // (return false = xterm 기본 차단) — 미진입 창의 휠이 방향키로 합성돼 Claude Code 프롬프트
  // 히스토리를 오염시키는 결함 봉인. 판단은 wheelgate 순수 함수(테스트 고정). less/man(트래킹
  // 무요청)은 술어 불충족 → 방향키 합성 보존. mac 롤백 스위치 off(reconcile=false)면 미등록.
  //
  // (a) ★Windows도 이제 등록한다(스펙 C-2 — 종전에는 미등록이었다). 다만 술어는 **다른 함수**이고
  //     판별자를 1003(any-motion)으로 좁혔다: claude fullscreen은 1000+1002+1003+1006("full")을
  //     켜므로 충족(=억제)이고, vim `mouse=a`는 통상 1003을 켜지 않아 불충족(=방향키 합성 보존
  //     → 현행 Windows vim 휠 UX 무회귀)이다. 근거와 최대 미확정은 wheelgate.ts의 (b)·(d) 주석.
  // (b) ★종전 미등록의 근거였던 "Windows claude는 기본 inline이라 문제2가 미발현"은 **반증됐다**:
  //     Claude Code 2.1.233의 fullscreen 판정 함수 ra()에 순수 Windows→inline 분기가 없고
  //     (Windows 관련 분기는 Windows∧SSH 하나뿐), settings의 tui 키가 없으면 최종 판정은 서버측
  //     기능 게이트가 한다 — 즉 화면 모드는 OS가 아니라 **계정·롤아웃**이 결정한다. 아무것도
  //     옵트인하지 않은 Windows 사용자에게도 fullscreen이 뜰 수 있으므로 방어가 필요하다.
  // (c) ★롤백: winWheelGuardOff(위 판독 — env/파일 게이트)면 등록하지 않는다 = 종전 동작 복귀.
  // (d) ★정직 고지 — 억제는 그 휠 노치를 **버린다**: 억제가 걸린 창에서 휠은 스크롤도 방향키도
  //     아닌 **무동작**이 된다(alt 화면엔 스크롤백이 없어 로컬 스크롤이라는 대안 자체가 없다).
  //     그 대가로 막는 것은 프롬프트 히스토리 오염(원 결함)이고, 억제 대상은 1003 을 켠 앱으로
  //     한정된다 — vim·less·man 은 술어 불충족이라 종전 동작 그대로다.
  //     ※ 종전 이 자리에 있던 deltaMode=DOM_DELTA_PAGE 절대 상한(pageMode 항)은 **제거했다**
  //       (2026-08-17). 근거 전문은 wheelgate.ts (c) — 요지는 그 항이 덮는 영역이 이중 가정의
  //       사각뿐인데 비용은 'PAGE 보고 환경에서 페이저 휠 전멸'이고 탈출구가 가드 전체 끄기
  //       (=원 결함 복원)뿐이었다는 것. 그래서 이 배선에는 WheelEvent 를 읽는 코드가 없다.
  // ★Windows 분기에 reconcile(정합기 롤백 스위치) 조건이 없는 이유: 장부 기록은 소비(consume)와
  //   무관하게 공통이다 — trackfilter의 ReconcilerState.consume 주석대로 win·reconcile=false
  //   인스턴스도 ledger는 채운다. ∴ cysMouseReconcilerOff는 '정합기 소비'의 스위치이고, 이 가드의
  //   스위치는 winWheelGuardOff다(둘을 섞으면 롤백 의미가 흐려진다). 그 규칙의 정본은 이제
  //   wheelgate.wheelHandlerKind 이고 8조합 진리표가 고정한다.
  // ★attachCustomWheelEventHandler 는 인스턴스당 단일 슬롯(덮어쓰기)이다 — 두 갈래가 다 등록되면
  //   뒤가 앞을 조용히 덮어 mac 억제가 사라진다 = 설계 위반. 종전에는 그것을 `else if` 한 단어가
  //   지켰고 그 계약을 지키는 테스트가 0건이었다(성찰3 테스트렌즈 major). 이제 판정을 순수 함수로
  //   내려 **반환값이 하나뿐인 타입**으로 강제한다 — 여기서 OS·게이트를 다시 읽지 마라.
  //   판정에 먹이는 입력 조립(장부 접근자 선택·xterm 리터럴)도 같은 이유로 순수 함수다:
  //   ledgerWantsAnyMotion 자리에 인접 접근자 ledgerWantsMouse 를 쓰면 Windows vim 휠이 죽는데,
  //   인라인이던 시절엔 그 오배선을 잡는 단언이 저장소에 0건이었다.
  const wheelKind = wheelHandlerKind({ isWindows: IS_WINDOWS, reconcile, winWheelGuardOff });
  if (wheelKind === "mac") {
    term.attachCustomWheelEventHandler(
      () => !shouldSuppressWheel(macGateInputs(term, trackFilter, allowAppMouse, IS_WINDOWS)),
    );
  } else if (wheelKind === "win") {
    // ★(0.14.45 · 성찰 M4) 억제가 **처음** 걸리는 pane 마다 한 번만 안내(폭주 금지 — pane 키당 1회 · 닫히면 거둔다). 억제 판정 자체는 그대로다.
    const noticeKey = paneKey(sid, socket);
    term.attachCustomWheelEventHandler(() => {
      const suppressed = shouldSuppressWheelWin(winGateInputs(term, trackFilter, allowAppMouse));
      if (winWheelNotice.shouldNotify(noticeKey, suppressed)) toast("health", WIN_WHEEL_NOTICE_TITLE, WIN_WHEEL_NOTICE_TEXT);
      return !suppressed;
    });
  }
  const un1 = await listen(ev.output_event, (e) => {
    outStamp.t = Date.now();
    const raw = b64ToBytes(e.payload as string);
    term.write(allowAppMouse ? raw : trackFilter.feed(raw), snapToBottom);
  });
  const un2 = await listen(ev.exited_event, () => {
    // 순서 고정(스펙 D4 ③): ①필터 잔여 carry 방류(시퀀스 중간 사망 시에도 바이트 소실 0)
    // ②정합기 reset — 장부 소거 + 8종 상수 DECRST 를 **필터 우회 term.write 직접** 기록
    //   (feed 재진입 금지 — 자기 스트리핑. 트래킹 소등·선택 복원, 1049l 미포함) ③종료 배너.
    const rest = trackFilter.flush();
    if (rest.length > 0) term.write(rest);
    term.write(trackFilter.reset());
    term.write("\r\n\x1b[31m[surface exited]\x1b[0m\r\n", snapToBottom);
  });
  // listen 등록을 마친 뒤에 스트림을 시작해야 초기 화면 snapshot(프롬프트)이 유실되지 않는다
  // (런치 시 첫 pane 빈 화면 버그 — snapshot이 listen 전에 emit되던 race 차단).
  await invoke("start_surface_stream", { socket, surfaceId: sid });

  let resizeTimer: number | undefined;
  const observer = new ResizeObserver(() => {
    clearTimeout(resizeTimer);
    resizeTimer = window.setTimeout(() => fitPane(rt, true), 60);
  });
  observer.observe(termHost);

  // unlisten 은 destroyPaneRuntime 이 전건 호출한다 — 이벤트 해제 외에 pane 수명에 묶인 타이머
  // 정리(cancelSendFail)도 여기 실어 필드를 늘리지 않는다(닫힌 pane 의 지연 토스트 차단).
  // ★cancelSendFail 을 **맨 앞**에 둔다: destroyPaneRuntime 의 forEach 는 앞 항목이 던지면
  //  뒤를 실행하지 못하므로, 뒤에 두면 un1/un2 가 던졌을 때 예약된 토스트가 죽은 pane 이름으로
  //  최대 3초 뒤 떠버린다. 순서 외의 의미는 없다(세 훅은 서로 독립).
  const rt: PaneRuntime = { sid, socket, el, termHost, roleEl, titleEl, usageEl, term, fit, unlisten: [cancelSendFail, un1, un2], observer, snapToBottom, keepReadingLine, lastOutputAt: () => outStamp.t, imeBusy: () => imeState.pending !== "", trackFilter };
  panes.set(paneKey(sid, socket), rt);
  return rt;
}

/// Fit only when actually laid out — a detached/hidden pane must not shrink the PTY.
/// MINCOLS: `onlyNew` (the observer, which fires all through a drag) sends a size only when a number changed. Every other caller
/// sends always: that puts back a size somebody else gave the PTY.
function fitPane(rt: PaneRuntime, onlyNew = false) {
  if (rt.termHost.offsetWidth < 60 || rt.termHost.offsetHeight < 40) return;
  rt.keepReadingLine(() => rt.fit.fit()); // ★B-230: 위를 읽던 사람은 폭 리플로우 뒤에도 읽던 줄에 남는다(keepReadingLine)
  rt.snapToBottom(); // 리사이즈 리플로우가 뷰포트를 바닥에서 밀어내는 경우 복귀
  const size = `${rt.term.rows}x${rt.term.cols}`;
  if (onlyNew && size === rt.sentSize) return;
  rt.sentSize = size;
  invoke("resize_surface", { socket: rt.socket, surfaceId: rt.sid, rows: rt.term.rows, cols: rt.term.cols }).catch(() => {
    rt.sentSize = undefined; // did not arrive: the next turn sends it again
  });
}

/// ★B-230(0.14.52 · U · H1): render() 는 보이는 pane 호스트를 전부 떼었다 다시 붙인다. WebKit 은 다시 붙인 `.xterm-viewport` 의 스크롤 위치를
///   0 으로 되돌리는데 xterm 은 제 위치(viewportY)를 그대로 갖고, 자기 캐시 값이 바뀔 때만 DOM 을 다시 맞춘다(xterm 5.5.0 Viewport.syncScrollArea).
///   그래서 크기가 같은 render 뒤에는 아무것도 고쳐지지 않았고, 다음 아래쪽 휠 한 칸(트랙패드 +1px 도)이 0 에서 계산돼 **첫 대화로 점프**했다
///   (B230-REPRO-REPORT · P0·P1 5/5). 한 행 갔다 오는 스크롤은 xterm 이 **자기** 갱신을 돌리게 하는 공개 API 길이다 — 위치는 xterm 의 지금
///   모델에서 다시 나오고(저장해 둔 옛 오프셋을 되살리지 않는다), 떠나 있던 동안 쌓인 출력도 그 모델에 이미 들어 있다. 한 태스크 안이라 중간
///   화면은 그려지지 않는다. 스크롤백이 없으면(대체 화면 포함) 할 일이 없다.
function resyncViewport(term: Terminal) {
  const b = term.buffer.active;
  if (b.baseY <= 0) return;
  const step = b.viewportY > 0 ? -1 : 1;
  term.scrollLines(step);
  term.scrollLines(-step);
}

function destroyPaneRuntime(sid: number, socket?: string) {
  const rt = panes.get(paneKey(sid, socket));
  if (!rt) return;
  rt.observer.disconnect();
  rt.unlisten.forEach((u) => u());
  rt.term.dispose();
  rt.el.remove();
  panes.delete(paneKey(sid, socket));
  winWheelNotice.forget(paneKey(sid, socket)); // ★(M4) 휠 억제 안내 1회 기록도 pane 과 함께 거둔다
}

// ---------- pane drag 이동 (탭을 끌어 자유 배치) ----------

type DropSide = "left" | "right" | "top" | "bottom";

function startPaneDrag(e0: MouseEvent, sid: number) {
  const start = { x: e0.clientX, y: e0.clientY };
  let dragging = false;
  let ghost: HTMLElement | null = null;
  let hint: HTMLElement | null = null;
  let target: { sid: number; side: DropSide } | null = null;
  let tabTarget: HTMLElement | null = null; // F6: 사이드바 ws 탭 위 드롭 = 전출

  const clearTabTarget = () => {
    tabTarget?.classList.remove("transfer-target");
    tabTarget = null;
  };
  const move = (e: MouseEvent) => {
    if (!dragging) {
      // 클릭(포커스)과 구분 — 6px 이상 움직여야 드래그 시작
      if (Math.abs(e.clientX - start.x) + Math.abs(e.clientY - start.y) < 6) return;
      dragging = true;
      ghost = document.createElement("div");
      ghost.id = "drag-ghost";
      ghost.textContent = panes.get(paneKey(sid, current()?.socket))?.titleEl.textContent || `surface ${sid}`;
      hint = document.createElement("div");
      hint.id = "drop-hint";
      hint.hidden = true;
      document.body.append(ghost, hint);
      document.body.classList.add("pane-dragging");
    }
    ghost!.style.left = `${e.clientX + 10}px`;
    ghost!.style.top = `${e.clientY + 10}px`;
    // F6: 사이드바 탭 히트테스트 — 탭 위면 전출 대상 표시(pane 분할 힌트와 배타)
    const hitEl = document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null;
    const tab = hitEl?.closest(".ws-tab") as HTMLElement | null;
    if (tab !== tabTarget) {
      clearTabTarget();
      if (tab?.dataset.wsId) {
        tabTarget = tab;
        tab.classList.add("transfer-target");
      }
    }
    if (tabTarget) {
      target = null;
      if (hint) hint.hidden = true;
      return;
    }
    const over = hitEl?.closest(".pane") as HTMLElement | null;
    target = null;
    if (over?.dataset.sid && Number(over.dataset.sid) !== sid) {
      const r = over.getBoundingClientRect();
      // 커서가 치우친 변 = 드롭 방향 (사분면 판정)
      const rx = (e.clientX - r.left) / r.width - 0.5;
      const ry = (e.clientY - r.top) / r.height - 0.5;
      const side: DropSide =
        Math.abs(rx) > Math.abs(ry) ? (rx < 0 ? "left" : "right") : (ry < 0 ? "top" : "bottom");
      target = { sid: Number(over.dataset.sid), side };
      const h = hint!;
      h.hidden = false;
      h.style.left = `${side === "right" ? r.left + r.width / 2 : r.left}px`;
      h.style.top = `${side === "bottom" ? r.top + r.height / 2 : r.top}px`;
      h.style.width = `${side === "left" || side === "right" ? r.width / 2 : r.width}px`;
      h.style.height = `${side === "top" || side === "bottom" ? r.height / 2 : r.height}px`;
    } else if (hint) {
      hint.hidden = true;
    }
  };
  const up = () => {
    window.removeEventListener("mousemove", move, true);
    window.removeEventListener("mouseup", up, true);
    ghost?.remove();
    hint?.remove();
    document.body.classList.remove("pane-dragging");
    const destWsId = tabTarget?.dataset.wsId;
    clearTabTarget();
    if (dragging && destWsId != null) void transferPaneToWs(sid, Number(destWsId));
    else if (dragging && target) movePane(sid, target.sid, target.side);
  };
  window.addEventListener("mousemove", move, true);
  window.addEventListener("mouseup", up, true);
}

// F6: pane 전출 — 동일 socket ws 간은 원자 트리 이동(transfer.ts 순수 로직),
// 크로스 부서(다른 socket)는 맥락보존 재인스턴스화(transferCrossDept).
async function transferPaneToWs(sid: number, destWsId: number) {
  const srcWs = current();
  const destWs = workspaces.find((w) => w.id === destWsId);
  if (!destWs || destWs === srcWs) return;
  if (srcWs.seat || destWs.seat) {
    // ★P17: a seat tab is the whole terminal area for one Codex seat - no pane enters it, its pane does not join a split
    toast("watchdog", "전출 불가", "Codex 좌석 탭에는 pane 을 옮기거나 꺼낼 수 없습니다");
    return;
  }
  if (destWs.pending) {
    toast("watchdog", "전출 불가", "대상 부서 데몬이 아직 준비 중입니다");
    return;
  }
  if ((destWs.socket ?? undefined) !== (srcWs.socket ?? undefined)) {
    return transferCrossDept(sid, srcWs, destWs);
  }
  // 가드: 전출 시점 pane 생존(reap 경합) — 죽은 sid를 대상 트리에 넣지 않는다
  if (!panes.has(paneKey(sid, srcWs.socket))) {
    toast("watchdog", "전출 불가", "pane이 이미 종료되었습니다");
    return;
  }
  const moved = transferTrees(srcWs.tree, destWs.tree, sid);
  if (!moved) {
    toast("watchdog", "전출 불가", "레이아웃에서 pane을 찾지 못했습니다");
    return;
  }
  // 원자 반영: 두 트리 동시 교체 → 단일 render(saveLayout 포함) — JS 단일 스레드의 동기 블록이라
  // 같은 sid가 두 트리에 걸친 중간 상태가 렌더·영속에 노출되지 않는다.
  srcWs.tree = moved.src;
  destWs.tree = moved.dest;
  if (focusedSid === sid) focusedSid = collectSids(srcWs.tree)[0] ?? null;
  render();
  if (focusedSid != null) setFocus(focusedSid);
  toast("feed", "pane 전출 완료", `→ ${destWs.name || UNTITLED}`);
}

// F6-2: 크로스 부서 전출 — 라이브 프로세스는 데몬 간 이주가 물리적으로 불가하므로,
// 핸드오프 문서로 맥락을 승계(HANDOFF_CONTRACT 5필드)한 뒤 대상 부서에서 재기동한다.
// 어느 단계든 실패 시 원본 무접촉(전출 실패=현상 유지). 원본 정리는 재기동 성공 후에만.
async function transferCrossDept(sid: number, srcWs: Workspace, destWs: Workspace) {
  const srcSock = srcWs.socket;
  const destSock = destWs.socket;
  if (!panes.has(paneKey(sid, srcSock))) {
    toast("watchdog", "전출 불가", "pane이 이미 종료되었습니다");
    return;
  }
  const r = (await invoke("list_surfaces", { socket: srcSock }).catch(() => null)) as {
    surfaces: { surface_id: number; live_cwd: string | null; role?: string | null; agent?: string | null }[];
  } | null;
  const me = r?.surfaces.find((s) => s.surface_id === sid);
  // fail-closed: RPC 실패·미발견이면 분류 불가 — 살아있는 에이전트를 '셸'로 오분류해
  // 핸드오프 없이 닫는 파괴 분기로의 fail-open 금지(적대검증 최강 공격 봉인).
  if (!me) {
    toast("watchdog", "전출 불가", "pane 상태를 확인할 수 없습니다(RPC 실패) — 원본은 그대로입니다");
    return;
  }
  // ★(0.14.31 · 성찰 C2 · blocking) 같은 원본의 **재시도는 관측만 재개한다.** 종전에는 재시도마다 새
  //   런처 셸 + `launch-agent`(멱등키 히트 → 목적지 확정 실패 → 셸 보존) 로 pane 이 하나씩 늘었고,
  //   120s 뒤에는 `claim_denied` 로 영구 불능이었다. 인계가 이미 적재된 원본은 인수 확인만 다시 기다린다
  //   (기동 0 · 적재 0 · 문서 0). 계획은 순수 함수(`transferRetryAction`)가 낸다.
  const recKey = paneKey(sid, srcSock);
  const prior = transfersInFlight.get(recKey);
  switch (transferRetryAction(prior, destSock)) {
    case "busy":
      toast("watchdog", "전출 진행 중", "이 pane 의 전출이 아직 진행 중입니다 — 중복 실행하지 않습니다");
      return;
    case "other-destination":
      toast(
        "watchdog",
        "전출 불가",
        `이 pane 은 앞선 전출이 다른 부서(surface:${prior?.destSid})에서 인수 확인 대기 중입니다 — 그쪽을 먼저 확인한 뒤 원본을 닫거나, 같은 부서로 다시 전출해 인수 확인을 재개하세요`,
      );
      return;
    case "resume":
      if (prior) {
        await awaitHandoffAck(sid, srcWs, destWs, { ...prior, state: "in-progress" }, recKey);
        return;
      }
      break;
    case "fresh":
      break;
  }
  const isAgent = !!(me.role || me.agent);
  const cwd = me.live_cwd ?? null;
  // 부서 노드는 cwd가 "/"(루트)로 뜨는 경우가 실측됨 — 루트류(/·드라이브 루트)·미확보 cwd는
  // 프로젝트 상대 경로(_round/handoffs)가 성립하지 않으므로 ~/.cys/transfers 로 폴백한다.
  const rootish = !cwd || cwd === "/" || /^[A-Za-z]:[\\/]?$/.test(cwd);
  // 역할 승계: 원 역할 그대로 재기동(무음 worker 강등 금지). 데몬 유래 값이지만 명령 조합에
  // 들어가므로 형식 가드([a-z0-9-]) — 벗어나면 worker 폴백. 리뷰어는 전용 CLI 처방(RESTART와 동일).
  const srcRole = me.role && /^[a-z0-9-]{1,32}$/.test(me.role) ? me.role : "worker";
  // ★(0.14.31 · WP-4) 리뷰어 재기동도 **launch-agent 경유**다. 종전엔 CLI 를 pane 에 직접
  // 주입해서(`agy …`·`codex …`) 그 좌석이 **역할 미등록·env 미주입**으로 떴다 — 데몬 roles 맵에
  // 없으니 `--to reviewer-*` 라우팅·deadman 감시·지침 주입이 전부 그 좌석을 비껴갔고, 사람은
  // 화면에 리뷰어가 떠 있으니 '살아 있다'고 읽었다(감사 에러 2 의 GUI 쪽 얼굴).
  // `--agent` 값은 **agents.json 어댑터 키**다(`gemini` — 그 어댑터의 cmd 가 `agy …` 다).
  // `agy` 를 키로 쓰면 `load_agent_spec` 이 못 찾아 기동 자체가 실패한다(cys boot 의 표와 동일).
  const LAUNCH_BY_ROLE: Record<string, string> = {
    "reviewer-gemini": "cys launch-agent --role reviewer-gemini --agent gemini",
    "reviewer-codex": "cys launch-agent --role reviewer-codex --agent codex",
  };
  const launchCmd = LAUNCH_BY_ROLE[srcRole] ?? `cys launch-agent --role ${srcRole} --agent claude`;
  // ★(R2 · codex blocking) 목적지 확정에는 **시킨 agent 종류**도 쓴다 — 종전엔 역할만 봐서
  //   같은 시간대에 뜬 다른 종류의 유일 후보가 목적지가 될 수 있었다. 명령 문자열 하나가
  //   진실원이므로 여기서 파싱한다(표를 두 벌로 만들지 않는다).
  const wantAgent = launchCmd.match(/--agent\s+([a-z0-9-]+)/)?.[1] ?? "claude";
  const ok = await confirmModal(
    "부서 간 전출",
    isAgent
      ? `부서 간 전출은 핸드오프 문서로 맥락을 승계한 재기동입니다(${srcRole} 역할로 재기동). ` +
          "진행 중이던 응답(라이브 추론 상태)은 이어지지 않습니다. 진행하시겠습니까?"
      : "이 pane은 에이전트 미등록(셸)입니다 — 같은 경로의 새 셸을 대상 부서에 만들고 이 pane을 닫습니다. 진행하시겠습니까?",
    "전출",
  );
  if (!ok) return;
  // 전출 기록 — 진행 중 표식(중복 클릭 차단). 인계 적재 전에 끝나면 지운다(재시도 = 새 전출).
  let reachedAwait = false;
  if (isAgent) {
    transfersInFlight.set(recKey, {
      state: "in-progress",
      destSocket: destSock,
      destSid: -1,
      launcherSid: null,
      handoffPath: "",
      role: srcRole,
      wantAgent,
      entryId: null,
      durable: null,
      sinceMs: Date.now(),
    });
  }
  try {
    let handoffPath: string | null = null;
    if (isAgent) {
      // ① 핸드오프 지시 주입 — clear_first(데몬 T3-13 권위 전달: Ctrl-U 정리→paste→지연 CR
      //    원자 제출). raw "\r" 동봉은 Claude CLI가 붙여넣기로 삼켜 미제출(e2e 실측 결함).
      const base = rootish
        ? `${(await invoke("home_dir_path")) as string}/.cys/transfers`
        : `${cwd}/_round/handoffs`;
      handoffPath = `${base}/transfer-${sid}-${Date.now()}.md`;
      const inst =
        `지금까지의 작업 상태를 HANDOFF_CONTRACT 5필드로 ${handoffPath} 에 기록하라` +
        `(디렉토리가 없으면 mkdir -p로 생성). 각 필드는 정확히 "## Decided" "## Rejected" "## Risks" ` +
        `"## Files" "## Remaining" 마크다운 헤더로 쓰고, 해당 없음은 "없음"으로 명기하라. ` +
        `5필드가 모두 기록된 파일이 전출 준비 완료 신호다.`;
      // ★R5 machineOrigin: 이 문안은 **UI 코드가 조립한 것**이지 사용자가 자판으로 친 것이
      // 아니다. 표식이 없으면 데몬이 오퍼레이터 토큰만 보고 배달 원장 기록을 억제하고, 그러면
      // 대상 pane 의 훅이 이 지시를 **오너 임무**로 기록해 자율 착수 게이트가 열린다(실측 관통).
      // 사용자 실키(sendRaw)에는 절대 붙이지 않는다 — 붙이면 오너 문장이 기계로 접힌다.
      await invoke("send_input", {
        socket: srcSock,
        surfaceId: sid,
        data: inst,
        clearFirst: true,
        machineOrigin: true,
      });
      // ② 5필드 내용 검증 대기(3초 간격·최대 120초) — 화면 파싱이 아니라 파일 내용 확인(결정론).
      stickyToast("transfer", "feed", "전출 준비 중", "핸드오프 기록 대기(최대 120초)…");
      // 파일 실존≠내용 유효 — 5필드(HANDOFF_CONTRACT)가 전부 갖춰질 때까지 대기한다.
      // 부분 기록(아직 쓰는 중)도 다음 틱에 재확인되므로 조기 통과가 없다.
      const FIELDS = ["## Decided", "## Rejected", "## Risks", "## Files", "## Remaining"];
      const deadline = Date.now() + 120_000;
      let ready = false;
      while (Date.now() < deadline) {
        await new Promise((res) => setTimeout(res, 3000));
        const head = (await invoke("read_text_head", { path: handoffPath }).catch(() => null)) as
          | string
          | null;
        if (head && FIELDS.every((f) => head.includes(f))) {
          ready = true;
          break;
        }
      }
      if (!ready) {
        toast(
          "watchdog",
          "전출 중단",
          "핸드오프가 기록되지 않았거나 5필드가 미완성입니다(120초) — 원본은 그대로입니다",
        );
        return;
      }
    }
    // ③ 대상 부서에 새 surface 생성 + 트리 편입(같은 경로에서 시작 — 루트류 cwd는 승계하지
    //    않고 데몬 기본값(home)으로: 루트 cwd pane 재생산 차단)
    const newSid = await newSurface(rootish ? null : cwd, destSock);
    // 목적지 **에이전트** 좌석(런처 셸과 다르다). 확정 전에는 null 이고, 확정 전에 원본을
    // 닫는 경로는 없다.
    let agentSid: number | null = null;
    // 기동 명령을 실제로 보냈는가 — 실패 롤백이 **런처 셸을 죽여도 되는지**의 유일한 근거다.
    let launchSent = false;
    // ★U3(0.14.41): 런처 셸도 대표 1/3 규칙으로 붙인다(대표 칸 밖 균등 몫 · 대표 없는 탭은 종전 규칙).
    //   아래 보상 롤백(replaceNode(…, newSid, () => null))은 모양과 무관하게 그대로 동작한다.
    destWs.tree = placeSeatSafe(destWs.tree, newSid, bareSeat(newSid), !!destWs.layoutManual);
    // ③ 이후 실패는 보상 트랜잭션 — 새 pane 회수+트리 복원으로 "원본 보존"을 거짓말이 아니게 한다.
    try {
      if (isAgent) {
        // ★(0.14.31 · WP-4 R1) `cys launch-agent` 는 **이 셸 안에서** 에이전트를 띄우지 않는다 —
        //   데몬에 **새 surface** 를 만든다(cys.rs `run_launch_agent_opts` → surface.create).
        //   종전 코드는 그 사실을 모른 채 런처 셸(newSid)을 계속 목적지로 삼아 준비 폴링과
        //   핸드오프 큐잉을 **빈 셸에** 하고 원본을 닫았다 — 리뷰어는 인계를 못 받고 작업
        //   세션은 사라졌다(리뷰어 blocking). 이제 런치 **전** id 집합을 스냅샷하고, 뒤에
        //   나타난 **그 역할·에이전트 관측된 새 좌석이 정확히 하나**일 때만 목적지로 확정한다.
        const beforeIds = (
          ((await invoke("list_surfaces", { socket: destSock }).catch(() => null)) as {
            surfaces: SurfaceRow[];
          } | null)?.surfaces ?? []
        ).map((x) => x.surface_id);
        const launchedAt = Date.now() / 1000; // surface.created_at 은 epoch 초다
        // ④ 에이전트 기동(노드 재기동 처방과 동일 명령) — UI 가 조립한 명령이므로 machineOrigin
        launchSent = true;
        await invoke("send_input", {
          socket: destSock,
          surfaceId: newSid,
          data: `${launchCmd}\r`,
          machineOrigin: true,
        });
        // 목적지 좌석 확정 폴링(최대 60초). **에이전트 관측**까지 요구한다 — 역할 등록만으로는
        // 신뢰 관문에 걸려 각성하지 못한 좌석을 '완료'로 읽을 수 있다(codex 적대검증 blocking).
        stickyToast("transfer", "feed", "전출 진행 중", "새 노드 기동·좌석 확정 대기…");
        const readyBy = Date.now() + 60_000;
        while (Date.now() < readyBy) {
          await new Promise((res) => setTimeout(res, 3000));
          const rr = (await invoke("list_surfaces", { socket: destSock }).catch(() => null)) as {
            surfaces: SurfaceRow[];
          } | null;
          const picked = pickLaunchedAgentSid(
            beforeIds, newSid, rr?.surfaces ?? [], srcRole, wantAgent, launchedAt,
          );
          if (picked != null) {
            agentSid = picked;
            break;
          }
        }
        if (agentSid == null) {
          // 확정 실패 = 목적지를 모른다. 여기서 원본을 닫으면 **아무도 받지 않는 인계**가 된다.
          // 실패 방향은 언제나 '전출 안 함'이다 — 아래 catch 의 보상 롤백으로 보낸다.
          throw new Error(
            "전출 목적지 좌석을 확정하지 못했습니다(기동 실패·역할 미등록·같은 역할 좌석 다중)",
          );
        }
        // ★(성찰 C1) 큐 적재는 **정확히 한 번**이고, 데몬 응답(`queue_entry_id`·`durable`)을
        //   영수증으로 읽는다(tauri `send_input` 이 응답을 그대로 돌려준다). 지시문은 수신자
        //   인수 확인 파일 쓰기를 요구한다(`handoffInstruction` — 원본 종료의 유일한 신호).
        const receipt = parseEnqueueReceipt(
          await invoke("send_input", {
            socket: destSock,
            surfaceId: agentSid,
            data: handoffInstruction(srcRole, handoffPath!),
            queued: true,
            // queued 는 배달자(Origin::Queue)가 별도로 기록하지만, 표식을 붙여 두면 경로가 바뀌어도
            // "UI 가 만든 문안"이라는 사실이 유지된다(누락 재발 방지 규칙: UI 조립 = 표식).
            machineOrigin: true,
          }),
        );
        // ★(R2 · codex blocking) **런처 셸을 닫지 않는다.** `close_surface` 는 그 셸의 자손을
        //   전부 kill 하는데(governance), 그 자손에는 아직 돌고 있을 수 있는 `cys launch-agent`
        //   가 있다 — 그것을 기동 도중에 죽이면 **지침이 주입되지 않은 역할 좌석**이 남는다
        //   (치명위험 ③). 데몬은 "그 명령이 끝났는가"를 UI 에 말해 주지 않으므로, 우리가 알 수
        //   없는 것을 근거로 죽이지 않는다. 셸 하나가 남는 대가는 사람이 1초에 닫을 수 있다.
        // ⑤ 인계가 적재됐다 — 여기서부터는 **전출 기록**이 진실이다(재시도 = 관측 재개).
        const rec: TransferRecord = {
          state: "in-progress",
          destSocket: destSock,
          destSid: agentSid,
          launcherSid: newSid,
          handoffPath: handoffPath!,
          role: srcRole,
          wantAgent,
          entryId: receipt.entryId,
          durable: receipt.durable,
          sinceMs: Date.now(),
        };
        transfersInFlight.set(recKey, rec);
        reachedAwait = true;
        render();
        await awaitHandoffAck(sid, srcWs, destWs, rec, recKey);
        return;
      }
      // 셸 pane: 인계할 맥락이 없다 — 같은 경로의 새 셸이 만들어졌으므로 원본을 정리한다.
      await closePane(sid, srcSock);
    } catch (e) {
      // 보상 롤백: 런처 셸은 **기동 명령을 보내지 않았을 때만** 회수한다.
      // ★(R2 · codex blocking) 종전에는 실패 경로에서 무조건 런처 셸을 닫았는데, 그 close 는
      //   자손을 전부 kill 한다 — 준비 대기가 60초를 넘겨 여기 온 경우 그 자손에는 아직 돌고
      //   있는 `cys launch-agent` 가 있고, 그것을 죽이면 **지침 없는 역할 좌석**이 남는다
      //   (성공 경로만 고쳤다면 같은 치명 경로가 catch 로 이사했을 뿐이다).
      //   런치를 보낸 뒤에는 셸을 남기고 사람에게 알린다 — 우리가 모르는 것을 죽이지 않는다.
      let rollbackError: string | null = null;
      if (!launchSent) {
        try {
          await closePane(newSid, destSock);
        } catch (rollback) {
          rollbackError = String(rollback).slice(0, 300);
        }
      }
      render();
      // ★(0.14.43 · J2 · I6 N2) 사유는 번역기를 거친다 — 데몬 원문의 'retry later or use --queued' 같은 처방은 GUI 사용자가 실행할 수 없다.
      //   번역표에 없는 오류는 원문 그대로 돌려주므로 정보 손실은 없다(재기동 경로 restartNode 와 같은 restartInvokeFailureReason).
      const why = restartInvokeFailureReason(e);
      toast(
        "watchdog",
        "전출 실패",
        !launchSent
          ? rollbackError !== null
            ? `${why} — 원본 pane은 보존됩니다. 새 pane surface:${newSid} 회수 실패(${rollbackError}) — 목적지 pane도 남겨 두었습니다.`
            : `${why} — 원본 pane은 보존되고 새 pane은 회수했습니다`
          : agentSid == null
            ? `${why} — 원본 pane은 보존됩니다. 목적지 런처 셸 surface:${newSid} 는 기동이 진행 중일 수 있어 남겨 두었습니다(확인 후 정리하세요)`
            : `${why} — 원본 pane은 보존됩니다. 목적지에 기동된 surface:${agentSid} 와 런처 셸 surface:${newSid} 는 살아 있으니 확인 후 정리하세요`,
      );
      return;
    }
    render();
    toast("feed", "부서 전출 완료", `→ ${destWs.name || UNTITLED} (surface:${newSid})`);
  } catch (e) {
    toast("watchdog", "전출 실패", `${restartInvokeFailureReason(e)} — 원본 pane은 보존됩니다`); // ★J2·N2: 사유는 번역기를 거친다(위 inner catch 와 같다)
  } finally {
    // 인계 적재에 이르지 못한 전출은 기록을 남기지 않는다(다음 시도는 새 전출). 적재 뒤에는
    // `awaitHandoffAck` 가 기록의 다음 상태(해제·인수 대기)를 소유한다.
    if (!reachedAwait) transfersInFlight.delete(recKey);
    dismissToast("transfer");
  }
}

/** 같은 원본 pane 의 진행 중 전출 기록(키 = `paneKey(sid, socket)`). 재시도는 이것으로 관측만 재개한다. */
const transfersInFlight = new Map<string, TransferRecord>();
/** 수신자 인수 확인 대기 상한 — 새 좌석이 전문 디렉티브를 읽고 프롬프트로 돌아온 뒤 큐가 배달되고
 *  에이전트가 인계 문서를 읽기까지의 시간(큐 대기 기본 상한 120s + 판독 여유). 넘기면 보류(원본 보존). */
const TRANSFER_ACK_WAIT_SECS = 180;

/** ★(0.14.31 · 성찰 C1·C2) 수신자 인수 확인 대기 → 원본 종료 결정. 실패 방향은 언제나 '원본 보존'이다.
 *
 * 종료 조건은 [`originCloseVerdict`] 하나다: 인수 확인 파일(`<handoff>.received`) 실존 ∧ 목적지 좌석이
 * **지금** 수신 가능(역할 · 생존 관측 · 종류 · 미종료 — 닫기 직전 재평가). 각성 래치(`awakened_at`)는
 * 보지 않는다(리뷰어는 구조적으로 못 낸다). 배달 이벤트도 보지 않는다(PTY writer 의 claim 이지
 * 에이전트의 소비가 아니다 — codex 설계 검토).
 *
 * 보류는 **인계를 다시 적재하지 않는다**: 기록을 `awaiting-ack` 로 남겨 다음 시도가 관측만 재개한다.
 * 목적지가 확정적으로 사라진 경우(종료 통지 · 좌석 소멸)에만 기록을 지운다 — 그때의 재시도는 새 전출이다.
 * 생존 미관측(null)·RPC 실패는 '모름'이라 기록을 보존한다(살아 있는 좌석 옆에 새 좌석을 띄우지 않는다). */
async function awaitHandoffAck(
  sid: number,
  srcWs: Workspace,
  destWs: Workspace,
  rec: TransferRecord,
  recKey: string,
) {
  const srcSock = srcWs.socket;
  const destSock = rec.destSocket;
  const ackPath = handoffAckPath(rec.handoffPath);
  transfersInFlight.set(recKey, { ...rec, state: "in-progress" });
  stickyToast(
    "transfer",
    "feed",
    "전출 진행 중",
    `인계 적재됨(항목 ${rec.entryId ?? "?"}${rec.durable === false ? " · 내구 미확정" : ""}) · 목적지 surface:${rec.destSid} 의 인수 확인 대기(최대 ${TRANSFER_ACK_WAIT_SECS}초)…`,
  );
  // ★(0.14.31 · 성찰 확인 · major · 계획 C2) 보류·실패의 **단일 출구**.
  //
  // 【무엇이 틀렸었나】 기록은 인수 확인 직후 `in-progress` 로 올라가는데, 그 뒤의 **예외 경로가
  // 기록을 되돌리지 않았다**. `close_surface` 가 일시 RPC 실패로 reject 하면(목적지는 인수했고
  // 원본 pane 은 그대로 열려 있다) 예외가 이 함수를 그냥 빠져나가고 기록은 `in-progress` 로 남는다
  // → 이후 모든 재시도가 [`transferRetryAction`] 에서 `busy`(무동작)로 끝난다. **아무 전출도 돌지
  // 않는데** GUI 전출이 세션 내내 죽는다(C2 가 요구한 '재시도 가능한 인계' 의 정반대).
  //
  // 【규율】 이 함수의 모든 비정상 출구는 여기를 지난다 — 기록을 재시도 가능한 상태
  // (`awaiting-ack`)로 되돌리거나(목적지 소멸이면 삭제) 하고, 사실을 말한다. 보류 토스트도
  // 이 한 자리다(검체가 그 유일성을 핀한다).
  const holdForRetry = (note: string, tail: string, drop = false) => {
    if (drop) transfersInFlight.delete(recKey);
    else transfersInFlight.set(recKey, { ...rec, state: "awaiting-ack" });
    render();
    toast("watchdog", "전출 보류", `${note} — ${tail}`);
  };
  let verdict: CloseVerdict = { close: false, hold: "not-acked", gone: false, note: "관측 전" };
  try {
    const deadline = Date.now() + TRANSFER_ACK_WAIT_SECS * 1000;
    for (;;) {
      const head = (await invoke("read_text_head", { path: ackPath }).catch(() => null)) as string | null;
      const acked = !!head && head.trim().length > 0;
      const rr = (await invoke("list_surfaces", { socket: destSock }).catch(() => null)) as {
        surfaces: SurfaceRow[];
      } | null;
      verdict = originCloseVerdict({
        row: rr?.surfaces?.find((x) => x.surface_id === rec.destSid),
        rowsObserved: rr != null,
        wantRole: rec.role,
        wantAgent: rec.wantAgent,
        entryId: rec.entryId,
        durable: rec.durable,
        acked,
      });
      if (verdict.close) break;
      if (verdict.hold === "destination" && verdict.gone) break;
      if (Date.now() >= deadline) break;
      await new Promise((res) => setTimeout(res, 3000));
    }
  } catch (e) {
    // 관측 중 예외 — 기록을 `in-progress` 로 두고 나가면 재시도가 영영 `busy` 다.
    dismissToast("transfer");
    holdForRetry(
      `인수 확인 관측 중 오류(${e})`,
      `인계는 적재됐고 원본 pane 은 보존했습니다(다시 적재하지 않습니다). 같은 부서로 다시 전출하면 인수 확인만 다시 기다립니다. 목적지 surface:${rec.destSid} 를 확인하세요.`,
    );
    return;
  } finally {
    dismissToast("transfer");
  }
  if (verdict.close) {
    // ⑥ 인수 확인 + 좌석 수신 가능 재확인 뒤에만 원본 정리. 기록은 여기서 끝난다.
    try {
      await closePane(sid, srcSock);
    } catch (e) {
      // 목적지는 인수했고 원본은 **열린 채**다 — 되돌릴 것이 없으므로 인수 대기로 남겨 재시도가
      // 종료만 다시 하게 한다(기동 0 · 적재 0). 여기서 나가면 그 pane 은 영영 `busy` 다.
      holdForRetry(
        `원본 pane 종료 실패(${e})`,
        `인계는 적재됐고 목적지 surface:${rec.destSid} 는 인수했습니다. 원본 pane 은 열린 채이니, 같은 부서로 다시 전출하면 인수 확인 뒤 원본 종료만 재시도합니다(기동·적재 0).`,
      );
      return;
    }
    transfersInFlight.delete(recKey);
    render();
    toast(
      "feed",
      "부서 전출 완료",
      `→ ${destWs.name || UNTITLED} (surface:${rec.destSid}) · 런처 셸 surface:${rec.launcherSid} 는 남아 있습니다(기동 완료 후 닫으세요)`,
    );
    return;
  }
  const gone = verdict.hold === "destination" && verdict.gone;
  holdForRetry(
    verdict.note,
    `인계는 적재됐고 원본 pane 은 보존했습니다(다시 적재하지 않습니다). ` +
      (gone
        ? "목적지가 사라졌으므로 같은 pane 을 다시 전출하면 새로 기동합니다. "
        : "같은 부서로 다시 전출하면 인수 확인만 다시 기다립니다(기동·적재 0). ") +
      `목적지 surface:${rec.destSid} 를 확인한 뒤 원본을 닫으세요. 런처 셸 surface:${rec.launcherSid} 도 남아 있습니다.`,
    gone,
  );
}

/// sid pane을 트리에서 떼어 target pane의 side 쪽에 분할 삽입한다.
function movePane(sid: number, targetSid: number, side: DropSide) {
  const ws = current();
  if (!ws.tree || sid === targetSid) return;
  const sids = collectSids(ws.tree);
  if (!sids.includes(sid) || !sids.includes(targetSid)) return;
  // ★U2: 옮기는 칸의 역할 기억을 함께 옮긴다(없어도 3초 틱이 다시 채우지만, 그 사이 종료되면 구멍 보류가 역할을 잃는다).
  let movedRole: string | undefined;
  ws.tree = replaceNode(ws.tree, sid, (old) => {
    if (old.type === "pane" && old.role) movedRole = old.role;
    return null;
  });
  const moved: Node = movedRole ? { type: "pane", sid, role: movedRole } : { type: "pane", sid };
  ws.layoutManual = true; // ★U3: pane 드래그 이동 = 사용자가 손댄 탭(대표를 다른 곳으로 옮겨도 자동이 끌어오지 않는다)
  if (!ws.tree) {
    ws.tree = moved;
  } else {
    const dir = side === "left" || side === "right" ? "row" : "col";
    const before = side === "left" || side === "top";
    ws.tree = replaceNode(ws.tree, targetSid, (old) => ({
      type: "split",
      dir,
      a: before ? moved : old,
      b: before ? old : moved,
    }));
  }
  render();
  setFocus(sid);
}

function setFocus(sid: number) {
  focusedSid = sid;
  const key = paneKey(sid, current()?.socket);
  for (const [id, rt] of panes) rt.el.classList.toggle("focused", id === key);
  // ★U6(0.14.41 · 반박 D2 blocking): 모달·팔레트가 떠 있으면 xterm 에 키보드 포커스를 주지 않는다.
  // 3초 틱의 자동 입양·surface.exited 가 여기를 부르면, 사용자가 모달 입력칸에 쓰던 글과 Enter 가
  // 뒤에 가려진 pane(주로 마스터) PTY 로 들어갔다. 표시(focused)·focusedSid 는 그대로 갱신한다.
  // ★S1 수정3(오너 2026-11-22): 카드·그룹 이름을 고치는 중에도 터미널에 키보드를 주지 않는다. 3초 틱의 자동 입양·
  //   좌석 종료가 여기를 부르면 이름 칸이 blur 로 '끝난 것'이 되어 치던 데까지만 저장되고, 그 뒤의 글자는 pane 으로
  //   들어갔다(위 U6 과 같은 사고의 인라인 편집 판). 표시(focused)·focusedSid 는 그대로 갱신한다.
  //   이름이 끝나면 그 끝의 render()·주인의 클릭이 pane 포커스를 준다 — 여기서는 빼앗지 않는다. 안쪽 두 줄(모달 가드)은
  //   글자 그대로다(기존 핀이 그 두 줄을 못박는다).
  if (!inlineRenameOpen(document)) {
    if (!modalLayerOpen(document)) panes.get(key)?.term.focus();
    else deferPaneFocusUntilModalsClose();
  }
  updateFtRoot(); // 파일 트리가 열려 있으면 선택한 surface의 폴더로 전환
}

// ★U6(0.14.41 · 리뷰1 minor #3): setFocus 가 모달 층 때문에 xterm 포커스를 건너뛰면, 모달이 전부
// 닫힌 뒤 한 박자 지나 pane 포커스를 한 번 되살린다(사용자가 pane 을 다시 클릭하지 않게). 다른 칸이
// 이미 포커스를 가졌으면 빼앗지 않는다. 호이스팅되는 함수 선언이고 절대 던지지 않는다(setFocus·3초
// 틱 보호 — 편의 기능이 부팅 경로를 깨면 안 된다).
function deferPaneFocusUntilModalsClose() {
  try {
    armDeferredPaneFocus({
      layerOpen: () => modalLayerOpen(document),
      focusLost: () => {
        const a = document.activeElement;
        return a == null || a === document.body;
      },
      restore: () => {
        if (focusedSid != null) setFocus(focusedSid);
      },
      watch: (cb) => {
        const mo = new MutationObserver(cb);
        mo.observe(document.body, { childList: true });
        return () => mo.disconnect();
      },
      later: (fn) => void setTimeout(fn, 0),
    });
  } catch {
    /* 관찰자를 못 만들어도 pane 포커스 흐름은 계속된다 */
  }
}

// 플랫폼별 단위(macOS·Linux=논리 px 그대로 · Windows=물리 px → /dpr) 환산은 droppoint.ts 단일 정의처.
// 환산한 CSS px 지점을 '직격'하는 pane만 찾는다.
// 폴백 없음 — 빗나간 드롭이 포커스 pane에 조용히 주입되던 오배달 footgun 제거.
// 호출측이 undefined를 무동작+토스트로 처리한다(무음 실패 금지).
function paneAtPointStrict(pos?: { x: number; y: number }): PaneRuntime | undefined {
  if (!pos) return undefined;
  const css = dropPointToCss(pos, window.devicePixelRatio || 1, DROP_PLATFORM);
  const hit = document.elementFromPoint(css.x, css.y) as HTMLElement | null;
  const paneEl = hit?.closest(".pane") as HTMLElement | null;
  if (!paneEl) return undefined;
  for (const rt of panes.values()) if (rt.el === paneEl) return rt;
  return undefined;
}

// 오배달은 '성공 토스트가 뜨는데 목적지가 틀린' 결함이다. 놓기 전에 목적지를 보여
// 사용자가 스스로 보정하게 한다(잔여 y 오프셋 tauri#10744 대비).
let osDropOver: PaneRuntime | null = null;
function setOsDropTarget(rt: PaneRuntime | undefined) {
  const next = rt ?? null;
  if (osDropOver === next) return;
  osDropOver?.el.classList.remove("drop-target");
  osDropOver = next;
  osDropOver?.el.classList.add("drop-target");
}

let revertInFlight = false;
async function revertSelected() {
  if (revertInFlight) return;
  const ws = current();
  if (!ws || ws.pending) {
    toast("health", "부서를 확인할 수 없습니다", "대상 창을 선택한 뒤 다시 시도하세요.");
    return;
  }
  const socket = ws.socket ?? null;
  // A switch away and back can restore the same object while the dialog is open.
  let remounted = false;
  const observer = new MutationObserver(() => { remounted = true; });
  observer.observe(root, { childList: true });
  const unchanged = () => current() === ws && !ws.pending && (ws.socket ?? null) === socket &&
    !remounted && observer.takeRecords().length === 0;
  revertInFlight = true;
  let release: string | undefined;
  try {
    const v = await invoke("repair_revert_bound", { action: "preview", socket }) as {
      empty?: boolean; reference: string; department: string; label: string; repair: string;
      revision: string; symptom: string; targets: string[]; hooks: string[];
    };
    if (v?.empty === true) {
      toast("health", "되돌릴 수리가 없습니다", v.label);
      return;
    }
    if (!v?.reference || !v.revision || !v.repair || !v.department || !v.label ||
        !Array.isArray(v.targets) || !Array.isArray(v.hooks)) throw Error("대상 수리를 확인할 수 없습니다.");
    release = v.reference;
    const effect = IS_WINDOWS
      ? "이 부서에 가장 최근에 적용된 수리 한 건을 적용 전 내용으로 되돌립니다. 윈도우에서는 바뀐 파일을 먼저 보관소로 옮긴 뒤 비어 있는 자리에 적용 전 내용을 놓습니다(맞바꾸기가 아닙니다). 새로 만든 파일은 보관소로 옮기기만 하고, 지운 파일은 적용 전 내용을 놓기만 하며, 훅 등록은 다시 등록합니다. 고친 사본은 보관소에 남습니다(cys repair status 로 확인). 업데이트가 그 파일을 이미 바꿨으면 아무것도 바꾸지 않고 그 사실을 알립니다."
        : "이 부서에 가장 최근에 적용된 수리 한 건을 적용 전 내용으로 되돌립니다. 바뀐 파일은 원자적 맞바꾸기로, 새로 만든 파일은 보관소로 옮겨서, 지운 파일은 적용 전 내용을 빈 자리에 놓아서 되돌리고, 훅 등록은 다시 등록합니다. 고친 사본은 보관소에 남습니다(cys repair status 로 확인). 업데이트가 그 파일을 이미 바꿨으면 아무것도 바꾸지 않고 그 사실을 알립니다.";
    const details = [v.label + " (" + v.department + ")", v.repair + " · " + v.revision,
      v.symptom || "증상 기록 없음", ...v.targets.map(s => "파일 · " + s), ...v.hooks.map(s => "훅 · " + s), effect];
    if (!unchanged() || !await confirmModal("직전 수리 되돌리기", details.join("\n")) || !unchanged()) return;
    release = undefined;
    const result = await invoke("repair_revert_bound", { action: "commit", socket, reference: v.reference }) as
      { repair: string; reverted: boolean; result?: { why?: string }; hook_step?: { error?: string } };
    const ok = result?.reverted === true && !result.hook_step?.error && result.repair === v.repair;
    toast(ok ? "watchdog" : "health", ok ? "직전 수리 되돌림" : "되돌리기 결과 확인 필요",
      [v.label, v.repair, result?.hook_step?.error ?? result?.result?.why ?? (ok ? "고친 사본을 보관했습니다." : "수리 상태를 확인하세요.")].join(" · "));
  } catch (e) {
    toast("health", "직전 수리 되돌리기 확인 필요", String(e));
  } finally {
    observer.disconnect();
    if (release) await invoke("repair_revert_bound", { action: "cancel", socket, reference: release }).catch(() => undefined);
    revertInFlight = false;
  }
}
// end bound revert

// ---------- render ----------

function render() {
  pruneEmptySeatTabs(); // ★P17 R1: selection and mounted host are decided together, after the emptied seat tab has left
  for (const rt of panes.values()) rt.el.remove();
  root.innerHTML = "";
  const ws = current();
  const tree = ws?.tree;
  // ★P17 U2: the shown tab does not hold the focused pane (a waiting seat tab): no focus, so close, split and insertion reach no hidden pane
  if (focusedSid != null && !collectSids(tree ?? null).includes(focusedSid)) focusedSid = null;
  // ★U2(0.14.41): 트리가 있어도 **보이는 칸이 없으면**(기한 지난 구멍만) idle 패널로 — 구멍만 남은 탭이 백지가 되지 않게.
  if (tree && nodeShown(tree, holeShownFor(ws?.socket))) root.appendChild(renderNode(tree));
  else if (ws?.pending) root.appendChild(renderDeptPending(ws)); // WP-10: 부서 준비 중 빈 pane 스피너·안내(★0.14.43 GU: 경과·단계 문구)
  else if (ws) root.appendChild(renderIdleWorkspace(ws)); // pane 0개 — 백지 대신 안내+손잡이
  renderWsTabs();
  // ★B-230(H1): 방금 다시 붙인 pane 의 뷰포트를 xterm 의 지금 위치에 다시 맞춘다(resyncViewport) — 크기가 같아 아래 fit 이 아무것도 안 할 때도.
  for (const sid of collectSids(current()?.tree ?? null)) {
    const rt = panes.get(paneKey(sid, current()?.socket));
    if (rt?.el.isConnected) resyncViewport(rt.term);
  }
  requestAnimationFrame(() => {
    for (const sid of collectSids(current()?.tree ?? null)) {
      const rt = panes.get(paneKey(sid, current()?.socket));
      if (rt) fitPane(rt);
    }
  });
  saveLayout();
}

// ★0.14.43(GU): 대기 화면(renderDeptPending)이 그려 둔 문구 갱신기 — 키 = 탭 번호. 단계 이벤트(onDeptCreateProgress)가 오면 전체 render() 대신
// 이 갱신기만 불러 문구 노드만 고친다(render() 를 다시 부르면 스피너가 다시 만들어진다). 엘리먼트가 떨어지면 아래 타이머가 자기 항목을 지운다 — 누수 0.
const deptPendingPainters = new Map<number, () => void>();

// WP-10: 부서 데몬 준비(tree:null) 동안 빈 pane 호스트에 중앙 스피너+안내 문구를 표시한다.
// 성공 시 tree가 채워져 자연 교체되고, 실패 시 placeholder 탭이 롤백된다(addDeptWorkspace 3분기 로직 불변).
// aria-busy 로 스크린리더에 진행/해소를 통지. 스피너 회전·정지는 CSS(prefers-reduced-motion)가 담당.
// ★0.14.43(GU): 문구는 deptprogress.ts 의 순수 함수가 만든다 — 주 문구(경과 시간 · 90초부터 '평소보다 오래')와 단계 줄('지금: …' · 팩이 단계를 알릴 때만)을
//   따로 그린다. 옛 문구의 '곧 끝난다'는 짧은 약속은 거짓이었다(실측 25~30초 · 느린 PC 는 1분 이상). 1초마다 경과를 고치는 타이머는 **이 엘리먼트의 수명에 묶는다**
//   (화면에서 떨어지면 — 탭 전환·render() 재생성·대기 종료 — 스스로 clearInterval · 누수 0). aria-live 는 주 문구가 아니라 **단계 줄에만** 건다
//   (주 문구는 1초마다 바뀌므로 스크린리더가 매초 읽지 않게 off). 모든 문자열은 textContent 로만 그린다.
function renderDeptPending(ws: Workspace): HTMLElement {
  const host = document.createElement("div");
  host.className = "pane dept-pending";
  host.setAttribute("aria-busy", "true");
  const box = document.createElement("div");
  box.className = "dept-pending-box";
  const spin = document.createElement("div");
  spin.className = "dept-spinner";
  spin.setAttribute("aria-hidden", "true");
  const msg = document.createElement("div");
  msg.className = "dept-pending-msg";
  msg.setAttribute("aria-live", "off");
  const stage = document.createElement("div");
  stage.className = "dept-pending-stage";
  stage.setAttribute("aria-live", "polite");
  if (ws.pendingSince === undefined) ws.pendingSince = Date.now(); // 방어: addDeptWorkspace 밖에서 만든 대기 탭도 경과를 센다
  const paint = () => {
    const since = ws.pendingSince === undefined ? Date.now() : ws.pendingSince;
    const t = deptPendingText((Date.now() - since) / 1000, ws.pendingStage);
    msg.textContent = t.main;
    stage.textContent = t.sub === null ? "" : t.sub;
  };
  paint();
  box.append(spin, msg, stage);
  host.appendChild(box);
  deptPendingPainters.set(ws.id, paint);
  const timer = setInterval(() => {
    if (!host.isConnected || !ws.pending) {
      clearInterval(timer);
      if (deptPendingPainters.get(ws.id) === paint) deptPendingPainters.delete(ws.id);
      return;
    }
    paint();
  }, 1000);
  return host;
}

// pane 이 하나도 없는 워크스페이스(tree:null · pending 아님)에 그리는 안내 패널 + 손잡이.
// ★왜 필요한가(2026-09-17 성찰 3회): 이 상태로 떨어지는 길이 여럿이다 — 회차 팬아웃 상한,
// 복원 총량 예산 소진, launch·셸 생성 실패/타임아웃, 데몬 무응답. 종전 render() 는 그 전부에
// **아무것도 그리지 않았다.** 사용자에게는 완전한 백지이고, 그 세션 안에서 되살릴 손잡이도
// 없었다(앱 재시작뿐). 이 판의 주제가 "화면에서 팀이 사라지지 않는다"인데 빈 탭이 백지면
// 체감은 같다. 본부 탭도 예산이 바닥나면 같은 상태가 되므로 **두 종류 모두** 여기서 받는다.
function renderIdleWorkspace(ws: Workspace): HTMLElement {
  const isDept = !!ws.socket;
  const host = document.createElement("div");
  host.className = "pane dept-pending"; // 스피너 없는 같은 레이아웃(별도 CSS 불요)
  host.setAttribute("aria-live", "polite");
  const box = document.createElement("div");
  box.className = "dept-pending-box";
  const msg = document.createElement("div");
  msg.className = "dept-pending-msg";
  // ★G5(2026-09-17 10라운드 · codex 5차 ⑤): 삭제했는데 **종료가 실패해 남은 탭**은 "앱을 다시 켜면
  //   준비됩니다"가 거짓이다 — 그 탭의 재시작은 '준비'가 아니라 **종료 재시도**이고, [지금 켜기]를 누르면
  //   `cys-dept launch` 가 묘비를 지워 **삭제 자체가 취소**된다. 실제 동작 그대로 말한다.
  // ★0.14.43(GU): 이 세션에서 **방금 만든 팀**(만든 지 60초 안)의 빈 탭은 '아직 켜지 않았습니다' 가 거짓이다 — 첫 자리가 붙는 중이다. 분기 1개
  //   (종료 실패 탭은 그대로 · 버튼은 그대로). 창이 끝나는 순간 문구를 한 번 다시 고친다(안 고치면 첫 자리가 영영 안 붙는 탭에 '붙이는 중' 이 남는다 —
  //   그때는 아래 버튼 문구가 맞다). 엘리먼트가 떨어졌으면(탭 전환 등) 아무것도 하지 않는다 — 다시 그릴 때 새로 판정한다.
  const idleText = (): string =>
    isDept
      ? ws.stopFailed
        ? "종료 실패 — 탭을 다시 닫아 재시도 / 지금 켜기를 누르면 삭제가 취소됩니다"
        : deptFirstSeatPending(ws.createdAt, Date.now())
          ? DEPT_FIRST_SEAT_TEXT
          : "이 부서는 아직 켜지 않았습니다 — 아래 버튼을 누르거나, 앱을 다시 켜면 준비됩니다."
      : "이 워크스페이스에 아직 열린 창이 없습니다 — 아래 버튼을 누르면 새 셸이 열립니다.";
  msg.textContent = idleText();
  if (isDept && !ws.stopFailed && deptFirstSeatPending(ws.createdAt, Date.now())) {
    setTimeout(() => {
      if (host.isConnected) msg.textContent = idleText();
    }, deptFirstSeatRemainingMs(ws.createdAt, Date.now()) + 50);
  }
  const btn = document.createElement("button");
  btn.className = "dept-idle-btn";
  btn.textContent = isDept ? "지금 켜기" : "새 셸 열기";
  btn.addEventListener("click", async () => {
    if (btn.disabled || ws.seat) return; // ★P17 R2 M1: a seat tab never gets the shell (its panel is drawn only when every tab is a seat tab)
    btn.disabled = true;
    btn.textContent = "여는 중…";
    try {
      if (isDept) {
        // ★K2-05(2026-09-17 한글 사용자명 감사): 표시명(ws.name · 한글 가능)은 부서명 인자가 아니다 — 소켓 → 레지스트리
        //   순으로만 구하고, 둘 다 없으면 사유를 말하고 멈춘다(deptlabel.ts deptLaunchName 주석).
        // ★E3(2026-09-17 6라운드 · codex 3차 ④): 레지스트리를 **먼저 한 번** 조회한다 — 종전 `deptLaunchName(ws.socket, null)`
        //   선행은 파서가 이름을 내면 조회를 건너뛰어 '등재 키 우선' 규칙을 호출부에서 무효화했다(등재 dept-2 · 저장
        //   pipe `\\.\pipe\cys-dept-DEPT-2` → `DEPT-2` → slug 충돌 rc 2). 판정·폴백은 순수부가 갖는다(resolveDeptLaunchName).
        //   ★C2/C4-a(3라운드): list_depts 판독 실패(cp949·손상)는 Err 다 — 빈 레지스트리로 접으면 사유가 '미등재'로
        //   둔갑하므로 조회 성공 여부를 받아 문구를 가른다.
        //   ★F4(2026-09-17 8라운드 · codex 4차 minor): 이 조회에도 복원 루프와 **같은 상한**(T_REG)을 건다 —
        //   종전에는 맨몸 invoke 라 데몬이 응답하지 않으면 버튼이 '여는 중…'(disabled)에서 무기한 멈췄다.
        //   타임아웃은 순수부가 조회 실패(regQueried:false · 파서 폴백)로 접는다.
        const resolved = await resolveDeptLaunchName(ws.socket, async () => {
          const r = (await rpcT(invoke("list_depts"), T_REG)) as { depts?: Record<string, { socket?: string }> };
          return r.depts ?? {};
        });
        const launchName = resolved.name;
        const regQueried = resolved.regQueried;
        if (!launchName) {
          throw new Error(
            regQueried
              ? `이 탭의 소켓에서 부서명을 찾지 못했습니다(소켓 규약 불일치 · 레지스트리 미등재): ${ws.socket}`
              : `이 탭의 소켓에서 부서명을 찾지 못했습니다(소켓 규약 불일치 · 레지스트리(depts.json) 판독 실패 — 미등재가 아닙니다): ${ws.socket}`,
          );
        }
        const r = (await invoke("launch_dept_daemon", { name: launchName })) as {
          socket?: string;
          socket_slug?: string;
        };
        if (r?.socket_slug && r?.socket) socketForSlug.set(r.socket_slug, r.socket);
        if (r?.socket) ws.socket = r.socket;
        ws.autoCreated = undefined; // 사용자가 직접 켰다 — 다음 기동부터 회차 상한 면제
        // ★G5: `cys-dept launch` 는 말미에 묘비를 해소한다 = **삭제가 취소됐다**. 안내도 같이 내린다
        //   (표식을 남기면 살아난 부서 탭이 계속 '종료 실패'라고 말한다).
        ws.stopFailed = undefined;
        render();
      } else {
        const sid = await newSurface(null, ws.socket, T_NEW);
        if (!workspaces.includes(ws) || ws.deleting) return;
        // ★U2: 기한 지난 구멍(기억 칸)만 있던 탭이면 기억은 지우지 않고 셸을 곁에 붙인다(역할이 돌아오면 제자리로).
        ws.tree = placeSeatSafe(ws.tree, sid, bareSeat(sid), !!ws.layoutManual);
        showNewShell(ws, sid, true); // ★P17 R2 M1: the owner may have chosen another tab meanwhile - then no re-mount and no focus
      }
      refreshPaneTitles(); // 노드가 뜨는 대로 입양
    } catch (e) {
      btn.disabled = false;
      btn.textContent = "다시 시도";
      toast("watchdog", isDept ? "부서를 켜지 못했습니다" : "셸을 열지 못했습니다", String(e));
    }
  });
  box.append(msg, btn);
  host.appendChild(box);
  return host;
}

// ★U2(0.14.41): 주인이 아직 안 온 역할 칸(구멍)의 보류 표시 — 스피너 + 문구 + 손잡이 둘.
// 복원이 **오지 않는** 경로(breaker·opt-out·phoenix 실패·agent 미상 skip·묘비)에서도 사용자가 이 칸에서 셸을 열거나
// (복구용 `cys boot` 등) 칸을 비울 수 있다 — 스피너만 남는 칸은 오너 정의 ④(글자 0)와 같은 체감이다(반박 U2 major ⓐ).
// 문구는 textContent 로만(역할 문자열은 데몬이 준 임의 문자열이다). 새 CSS 는 버튼 간격 한 줄뿐(.role-slot).
function renderRoleSlot(node: { sid: number; role?: string }): HTMLElement {
  const ws = current();
  const holeSid = node.sid;
  const host = document.createElement("div");
  host.className = "pane dept-pending role-slot";
  host.setAttribute("aria-busy", "true");
  host.setAttribute("aria-live", "polite");
  const box = document.createElement("div");
  box.className = "dept-pending-box";
  const spin = document.createElement("div");
  spin.className = "dept-spinner";
  spin.setAttribute("aria-hidden", "true");
  const msg = document.createElement("div");
  msg.className = "dept-pending-msg";
  msg.textContent = roleSlotText(node.role);
  const shellBtn = document.createElement("button");
  shellBtn.className = "dept-idle-btn";
  shellBtn.textContent = "새 셸 열기";
  const clearBtn = document.createElement("button");
  clearBtn.className = "dept-idle-btn";
  clearBtn.textContent = "칸 비우기";
  shellBtn.addEventListener("click", async () => {
    if (shellBtn.disabled || !ws || daemonActionBlocked()) return;
    shellBtn.disabled = true;
    clearBtn.disabled = true;
    shellBtn.textContent = "여는 중…";
    try {
      const sid = await newSurface(null, ws.socket, T_NEW);
      if (!workspaces.includes(ws) || ws.deleting) return;
      // 그 칸이 아직 구멍이면 그 자리에, 그새 역할이 돌아와 결속됐으면 대표 1/3 규칙으로 — 어느 쪽이든 셸은 화면에 붙는다.
      ws.tree = fillHole(ws.tree, holeSid, sid) ?? placeSeatSafe(ws.tree, sid, bareSeat(sid), !!ws.layoutManual);
      holeUntil.delete(paneKey(holeSid, ws.socket));
      showNewShell(ws, sid, true); // ★P17: with the owner on another tab nothing is re-mounted and no focus is taken
    } catch (e) {
      shellBtn.disabled = false;
      clearBtn.disabled = false;
      shellBtn.textContent = "다시 시도";
      toast("watchdog", "셸을 열지 못했습니다", String(e));
    }
  });
  clearBtn.addEventListener("click", () => {
    if (clearBtn.disabled || !ws) return;
    ws.tree = dropHole(ws.tree, holeSid); // 사용자가 기억을 지웠다 — 이 칸은 다시 보류되지 않는다
    holeUntil.delete(paneKey(holeSid, ws.socket));
    render();
  });
  box.append(spin, msg, ...(ws?.seat ? [] : [shellBtn]), clearBtn); // ★P17: a seat tab is one pane - its waiting slot offers "clear" only
  host.appendChild(box);
  return host;
}

function renderNode(node: Node): HTMLElement {
  if (node.type === "pane") {
    if (node.sid < 0) return renderRoleSlot(node); // ★U2: 보류 중인 구멍(보이는 구멍만 여기 온다)
    const rt = panes.get(paneKey(node.sid, current()?.socket));
    if (rt) return rt.el;
    const placeholder = document.createElement("div");
    placeholder.className = "pane";
    placeholder.textContent = `surface:${node.sid} (없음)`;
    return placeholder;
  }
  // ★U2(0.14.41): 기한 지난 구멍 쪽은 **접는다**(형제가 그 몫을 갖는다 · 기억은 트리에 남는다). 이 split 은
  //   보이는 것으로 판정돼 여기 왔으므로 적어도 한쪽은 보인다.
  const vis = holeShownFor(current()?.socket);
  if (!nodeShown(node.a, vis)) return renderNode(node.b);
  if (!nodeShown(node.b, vis)) return renderNode(node.a);
  const div = document.createElement("div");
  div.className = `split ${node.dir}`;
  const aEl = renderNode(node.a);
  const bEl = renderNode(node.b);
  const divider = document.createElement("div");
  divider.className = "divider";
  const ratio = node.ratio ?? 0.5;
  aEl.style.flex = `${ratio} 1 0%`;
  bEl.style.flex = `${1 - ratio} 1 0%`;
  attachDividerDrag(divider, div, node, aEl, bEl);
  div.append(aEl, divider, bEl);
  return div;
}

function attachDividerDrag(
  divider: HTMLElement,
  container: HTMLElement,
  node: Node & { type: "split" },
  aEl: HTMLElement,
  bEl: HTMLElement,
) {
  divider.addEventListener("mousedown", (down) => {
    down.preventDefault();
    divider.classList.add("dragging");
    const horizontal = node.dir === "row";
    const origin = horizontal ? down.clientX : down.clientY;
    let dragged = false;
    const move = (e: MouseEvent) => {
      // ★U3(0.14.41): 3px 이상 **실제로** 움직였을 때만 '사용자가 손댄 탭'으로 본다 — mousedown 의 클래스 변경이
      //   부르는 합성 mousemove(WebView2·WebKit)나 클릭만으로는 켜지지 않는다(반박 U3 D8).
      if (!dragged && Math.abs((horizontal ? e.clientX : e.clientY) - origin) >= 3) dragged = true;
      const rect = container.getBoundingClientRect();
      const pos = horizontal ? e.clientX - rect.left : e.clientY - rect.top;
      const size = horizontal ? rect.width : rect.height;
      const ratio = Math.min(0.85, Math.max(0.15, pos / size));
      node.ratio = ratio;
      aEl.style.flex = `${ratio} 1 0%`;
      bEl.style.flex = `${1 - ratio} 1 0%`;
    };
    const up = () => {
      divider.classList.remove("dragging");
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
      if (dragged) {
        // 이 탭은 이제 자동 배치가 비율을 리셋·재배치하지 않는다(대표 폭은 새 좌석으로 줄지 않는다). `정렬` 이 끈다.
        const cw = current();
        if (cw) cw.layoutManual = true;
      }
      saveLayout();
      for (const sid of collectSids(node)) {
        const rt = panes.get(paneKey(sid, current()?.socket));
        if (rt) fitPane(rt);
      }
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  });
}

// ---------- 사이드바 드래그 순서 변경 (ws 탭·그룹 섹션) ----------
// HTML5 draggable API는 Tauri wry/WKWebView가 가로채 신뢰 불가 → attachDividerDrag처럼
// mousedown + window mousemove/mouseup로 직접 구현. 배열 변형은 reorder.ts 순수 함수가 담당,
// 여기선 히트테스트·삽입 표시선·render()만.

// 삽입 위치 표시선(fixed) — 앵커 rect의 위/아래 모서리에 2px 라인. pointer-events:none로 히트테스트 방해 차단.
function makeDropLine(): HTMLElement {
  const el = document.createElement("div");
  el.className = "ws-drop-indicator";
  el.hidden = true;
  document.body.appendChild(el);
  return el;
}
function placeDropLine(el: HTMLElement, left: number, edgeY: number, width: number) {
  el.hidden = false;
  el.style.left = `${left}px`;
  el.style.top = `${edgeY - 1}px`;
  el.style.width = `${width}px`;
}
// 실제 드래그(임계 초과) 뒤에 뒤따르는 합성 click을 1회 삼킨다(그룹 name focus 등 오발 방지).
// click이 안 오면 setTimeout으로 자기청소 → 미래의 무관한 click을 먹지 않는다.
function suppressNextClick() {
  const h = (ev: Event) => {
    ev.stopPropagation();
    ev.preventDefault();
    cleanup();
  };
  const cleanup = () => window.removeEventListener("click", h, true);
  window.addEventListener("click", h, true);
  setTimeout(cleanup, 0);
}

// ws 탭 드래그: ungrouped·그룹 body 내 재정렬 + 그룹 간 이동. 4px 임계 후에만 드래그 시작.
function startWsDrag(e0: MouseEvent, srcId: number) {
  const start = { x: e0.clientX, y: e0.clientY };
  let dragging = false;
  let line: HTMLElement | null = null;
  let drop: { destGroupId: number | undefined; anchorId: number | null; before: boolean } | null = null;

  const move = (e: MouseEvent) => {
    if (!dragging) {
      if (Math.abs(e.clientX - start.x) + Math.abs(e.clientY - start.y) < 4) return; // 클릭과 구분
      dragging = true;
      // 소스 노드는 mousedown 시 ws 전환 render()로 교체됐을 수 있어 id로 재조회
      document.querySelector(`#ws-tabs .ws-tab[data-ws-id="${srcId}"]`)?.classList.add("ws-dragging");
      line = makeDropLine();
      document.body.classList.add("ws-reordering");
    }
    const el = document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null;
    drop = null;
    const overTab = el?.closest<HTMLElement>(".ws-tab[data-ws-id]");
    if (overTab && Number(overTab.dataset.wsId) !== srcId) {
      const r = overTab.getBoundingClientRect();
      const before = e.clientY < r.top + r.height / 2; // 커서가 상반부면 앞
      const anchor = workspaces.find((w) => w.id === Number(overTab.dataset.wsId));
      drop = { destGroupId: anchor?.groupId, anchorId: anchor!.id, before };
      placeDropLine(line!, r.left, before ? r.top : r.bottom, r.width);
    } else if (overTab) {
      line!.hidden = true; // 소스 자기 위 = no-op
    } else {
      const sec = el?.closest<HTMLElement>(".ws-group[data-group-id]");
      if (sec) {
        // 그룹 헤더·body 빈 영역 위 → 그 그룹 끝에 추가
        drop = { destGroupId: Number(sec.dataset.groupId), anchorId: null, before: false };
        const r = sec.getBoundingClientRect();
        placeDropLine(line!, r.left, r.bottom, r.width);
      } else if (el?.closest("#ws-tabs")) {
        // ungrouped 빈 영역 → ungrouped 끝에 추가
        drop = { destGroupId: undefined, anchorId: null, before: false };
        const bar = document.getElementById("ws-tabs")!;
        const tabs = bar.querySelectorAll<HTMLElement>(":scope > .ws-tab[data-ws-id]");
        const lastR = (tabs[tabs.length - 1] ?? bar).getBoundingClientRect();
        placeDropLine(line!, lastR.left, tabs.length ? lastR.bottom : lastR.top, lastR.width);
      } else {
        line!.hidden = true;
      }
    }
  };
  const up = () => {
    window.removeEventListener("mousemove", move, true);
    window.removeEventListener("mouseup", up, true);
    line?.remove();
    document.body.classList.remove("ws-reordering");
    document.querySelector(`#ws-tabs .ws-tab[data-ws-id="${srcId}"]`)?.classList.remove("ws-dragging");
    if (dragging) suppressNextClick();
    if (dragging && drop) {
      // activeWs는 인덱스 — 배열 변형 전 활성 ws의 id를 잡아 변형 후 재계산(엉뚱한 탭 활성화 방지).
      // reorderWorkspace는 새 배열(그룹 이동 시 src는 클론)을 돌려주므로 참조가 아닌 id로 찾는다.
      const actId = workspaces[activeWs]?.id;
      const next = reorderWorkspace(workspaces, srcId, drop.destGroupId, drop.anchorId, drop.before);
      workspaces.splice(0, workspaces.length, ...next); // 배열 identity 유지(코드베이스가 splice로 변형)
      activeWs = Math.max(0, workspaces.findIndex((w) => w.id === actId));
      render(); // saveLayout 직접 호출 금지 — render가 부른다(멤버0 그룹 해체도 normalizeGroups가)
    }
  };
  window.addEventListener("mousemove", move, true);
  window.addEventListener("mouseup", up, true);
}

// 그룹 섹션 드래그: groups 배열 순서 변경. pinned/unpinned tier 분리는 reorderGroup이 클램프.
function startGroupDrag(e0: MouseEvent, srcId: number) {
  const start = { x: e0.clientX, y: e0.clientY };
  let dragging = false;
  let line: HTMLElement | null = null;
  let drop: { anchorId: number; before: boolean } | null = null;

  const move = (e: MouseEvent) => {
    if (!dragging) {
      if (Math.abs(e.clientX - start.x) + Math.abs(e.clientY - start.y) < 4) return;
      dragging = true;
      document.querySelector(`#ws-tabs .ws-group[data-group-id="${srcId}"]`)?.classList.add("ws-dragging");
      line = makeDropLine();
      document.body.classList.add("ws-reordering");
    }
    const el = document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null;
    const head = el?.closest<HTMLElement>(".ws-group-head");
    drop = null;
    const sec = head?.closest<HTMLElement>(".ws-group[data-group-id]");
    if (head && sec && Number(sec.dataset.groupId) !== srcId) {
      const r = head.getBoundingClientRect();
      const before = e.clientY < r.top + r.height / 2;
      drop = { anchorId: Number(sec.dataset.groupId), before };
      placeDropLine(line!, r.left, before ? r.top : r.bottom, r.width);
    } else {
      line!.hidden = true;
    }
  };
  const up = () => {
    window.removeEventListener("mousemove", move, true);
    window.removeEventListener("mouseup", up, true);
    line?.remove();
    document.body.classList.remove("ws-reordering");
    document.querySelector(`#ws-tabs .ws-group[data-group-id="${srcId}"]`)?.classList.remove("ws-dragging");
    if (dragging) suppressNextClick();
    if (dragging && drop) {
      groups = reorderGroup(groups, srcId, drop.anchorId, drop.before);
      render(); // 그룹 순서만 바뀌므로 activeWs 재계산 불요
    }
  };
  window.addEventListener("mousemove", move, true);
  window.addEventListener("mouseup", up, true);
}

// ---------- 정렬: 역할(role) 기반 고정 배치 ----------
// 현재 워크스페이스의 살아있는 surface를 역할별 표준 자리로 재배치한다(규칙의 정의처 = seatlayout.ts roleLayout):
//   · 왼쪽 끝 컬럼  = master **혼자** — ★U3(0.14.41): 폭은 pane 영역의 **1/3** 고정
//   · 가운데        = worker·미분류 surface를 나머지 2/3 안에서 같은 폭 컬럼으로 균등 분배(좌→우 순서 보존)
//   · 오른쪽 끝 컬럼 = 리뷰어 열: reviewer-gemini(agy) / reviewer-codex(codex) / 그 밖의 리뷰어 / **맨 아래 cso·cso-N**
//                     — 같은 높이로 나눈다(리뷰어 2 + CSO = 각 1/3 · 리뷰어 1 = 각 1/2 · 리뷰어 3 = 각 1/4).
//                     ★S1 수정1(오너 2026-11-22): CSO 는 대표 칸이 아니라 이 열에 선다.
// ★U3: 정렬은 '표준 복귀'다 — 사용자가 끈 비율·수동 표식(layoutManual)을 초기화하고, 보류 중이던 빈 역할 칸(구멍)
//   기억도 지운다(살아 있는 칸으로 새로 짠다). 정렬 뒤에도 divider 는 다시 끌 수 있다.
// divider 1px·pane 헤더 등으로 컬럼 폭엔 셀 1칸 이내 잔차가 있을 수 있다.
async function actionEqualize() {
  const ws = current();
  if (!ws?.tree) return;
  const live = collectSids(ws.tree).filter((sid) => panes.has(paneKey(sid, ws.socket))); // 죽은/placeholder 노드 제외 (F4 복합키)
  if (live.length < 2) return; // 0~1개는 정렬할 대상이 없음
  // 역할은 데몬 surface.list에서 조회 (UI 생성 pane은 role=null → 가운데로)
  const roleOf = new Map<number, string | null>();
  try {
    const r = (await invoke("list_surfaces", { socket: ws.socket })) as { surfaces: { surface_id: number; role: string | null }[] };
    for (const s of r.surfaces) roleOf.set(s.surface_id, s.role);
  } catch {
    /* 데몬 일시 미응답: role 없이 진행 → 전부 가운데 균등 */
  }
  ws.tree = roleLayout(live, (s) => roleOf.get(s));
  ws.layoutManual = false; // ★U3: 정렬 = 표준 복귀(이후 새 좌석은 대표 1/3 규칙으로 자동 배치)
  render(); // 새 트리로 DOM 재구성 + fitPane→resize_surface + saveLayout
}

// ---------- workspace tabs ----------

// org.status를 워크스페이스별 socket마다 1콜 조회해 노드 신호 맵에 캐싱한다(B3).
// 응답 키: 노드배열=surfaces, 대기수=중첩 feed.pending (top-level pending 아님).
async function refreshSidebarStatus(supersede = false, statusOnly = false) {
  const job = statusOnly ? undefined : requestApprovalRefresh(ccOpen && ccTab === "feed", supersede);
  const sockets = new Set(workspaces.map((w) => w.socket));
  const pending = new Map<string | undefined, number>();
  for (const sock of sockets) {
    // ★상한·in-flight 가드(2026-09-16 성찰 1회): 종전 이 루프는 소켓별 try/catch 로 격리는 됐지만
    // **시간 상한이 없었다.** 먹통 데몬 하나가 여기서 영원히 대기하면 승인 배지·CTX 경고·사망
    // 카운트가 통째로 얼어붙고(겉은 멀쩡해 보여 발견이 더 어렵다), 10초마다 같은 소켓에 요청이
    // 쌓인다. 3초 틱과 같은 규약으로 막는다.
    const sbKey = `org:${sock ?? ""}`;
    if (!claimFlight(sbKey)) continue;
    try {
      const orgCall = invoke("org_status", { socket: sock });
      releaseFlightWhenSettled(sbKey, orgCall);
      const r = (await rpcT(orgCall, T_LIST)) as {
        surfaces?: any[];
        feed?: { pending?: number };
      };
      const count = r.feed?.pending;
      if (typeof count === "number" && Number.isSafeInteger(count) && count >= 0) pending.set(sock, count);
      for (const n of r.surfaces ?? [])
        nodeSig.set(`${sock}#${n.surface_id}`, {
          role: n.role,
          state: seatState(n), // ★U12 자기보고는 신선할 때만(종전은 나이 무관 — 낡은 working 이 영구 초록)
          ctx_pct: pickCtx(n).pct, // ★WP6-2 실측 > 신선한 자기보고 · 결측 null(종전은 자기보고 우선 = 정본 역순)
          idle_secs: n.idle_secs,
          agent_alive: n.agent_alive,
          hollow: isHollowSeat(n, Date.now(), HOLLOW_GRACE_UI), // ★U12 이름표만 남은 빈 자리(표시 전용 — 파괴·재기동 판정에 쓰지 않는다)
          unregistered: isUnregisteredRoleSeat(n), // ★U12(리뷰1 #3) 등록 에이전트 없는 역할 좌석 — 빈 자리 판정 제외 · 중립 표식만
          at: Date.now(), // ★U4-A5① 성공 조회 시각 — 실패는 덮어쓰지 않으므로 3×주기 뒤 '미확인'이 된다
        });
      // ★0.14.45 좌석별 계정 — 키가 없으면(구버전 데몬) present=false 로 적는다(값을 지어내지 않는다). 실패 조회는 덮어쓰지 않으므로 낡음 창 뒤 '계정 미확인'.
      for (const n of r.surfaces ?? []) {
        if (!n || typeof n !== "object") continue;
        seatAccts.set(`${sock}#${n.surface_id}`, {
          present: Object.prototype.hasOwnProperty.call(n, "account"),
          raw: n.account,
          role: typeof n.role === "string" ? n.role : null,
          exited: n.exited === true,
          at: Date.now(),
        });
      }
    } catch {
      /* 부서 데몬 일시 부재 */
    }
  }
  if (job) {
    await job.done;
    if (approvalRefresh.current(job.generation)) finishApprovalReads(job.generation, pending);
  }
  renderWsTabs(); // 신호 반영 재렌더
  // ★U1 사용량 패널 — 새 타이머 없이 이 10초 틱(과 이벤트 구동 호출)에 얹는다. 조회는 부팅 유예·30초 간격·
  //   in-flight 가드 뒤에서만 나가므로 대부분 즉시 반환한다(status.changed 폭주에도 RPC 0).
  //   반드시 **void(비대기)** — ceoIsActivelyGenerating 이 이 함수를 await 하므로, 여기서 조회를 기다리면
  //   승인 자동전환 판정이 부서 소켓 수만큼 늦어진다. 렌더는 '관측 N분 전'·리셋 지남을 조회 없이 전진시킨다.
  void refreshAccountsShared(false);
  renderUsageBar();
}

// ---------- U1 사이드바 사용량 패널 (#wsbar-usage) ----------
// 판정·표기는 usagebar.ts(순수 · usagebar.test.ts), 여기는 조회·DOM 배선만(usagewiring.test.ts 가 배선 핀).
// ★표시 전용: 에이전트 입력 경로(send·queue·send-key)·statusline 파서·nodeSig 폴백을 만들지 않는다(설계 금지).
const ACCT_FLIGHT_KEY = "acct:all"; // claimFlight 키 — 기존 `list:`·`org:` 키와 겹치지 않는다
// 넘기면: 이번 회차 사용량 조회를 JS 쪽에서 포기 — 직전 값 유지·실패 1회 계상(3회 연속이면 '데몬 응답 없음').
//   Rust usage_accounts_all 은 0.14.42 부터 소켓마다 2초 상한으로 **동시에** 묻는다(종전 순차 — 부서가 여럿이면
//   합이 커져 부분 성공 결과까지 버렸다). 상한은 여유로 그대로 둔다. in-flight 는 원 호출이 실제로
//   끝날 때 풀리므로(releaseFlightWhenSettled) 여기서 포기해도 같은 데몬에 요청이 쌓이지 않는다.
const T_ACCT = winScaled(20_000); // 넘기면: 위 주석 — 값 유지·실패 계상(재시도는 다음 틱)
// 복원 완료를 처음 본 뒤 이 시간 동안은 사이드바 경로로 조회하지 않는다 — Windows 기동 직후의 named pipe
// fan-out(PIPE_BUSY 231 실사고)에 조회를 얹지 않기 위해서다. CC Live(force)는 사람이 연 것이라 예외.
const ACCT_BOOT_GRACE_MS = winScaled(15_000);
const ACCT_SIDEBAR_MIN_MS = 30_000; // 사이드바 경로 최소 조회 간격(CC Live 가 열려 있으면 그쪽 5초 조회를 공유)
let acctStartedAtMs: number | null = null;
let acctLastAttemptAtMs: number | null = null;
let acctOkAtMs: number | null = null;
let acctFailStreak = 0;
// 직전에 그린 본문 모델의 직렬화 — 같으면 본문을 다시 만들지 않는다(리뷰1 M5). refreshSidebarStatus 는 10초 틱 말고도
// 이벤트(status.changed 등)로 수시로 불리는데, 그때마다 replaceChildren 으로 갈아 끼우면 호버 중인 계정 툴팁
// (이메일·집계 범위)이 사라진다. 모델에는 '관측 N분 전'·리셋 지남이 들어 있어 값이 바뀌면 그대로 다시 그린다.
let usageBodySig = "";
const USAGE_COLLAPSED_KEY = "cys-wsbar-usage-collapsed"; // 뷰어별 편의 설정(접힘) — 저장 실패는 무시
const USAGE_INUSE_TIP = "지금 로그인돼 쓰이고 있는 계정"; // '● 사용 중' 배지·점 공용 툴팁(0.14.43)
let usageCollapsed = false;
try {
  usageCollapsed = localStorage.getItem(USAGE_COLLAPSED_KEY) === "1";
} catch {
  /* 저장소 차단 — 펼친 채로 시작 */
}
// ★0.14.44(D1) 보기 방식(자동 · 모두 · 하나)과 제공자 묶음 접기 상태 — 뷰어별 편의 설정. 읽기·쓰기 모두 try 안(저장소 차단·깨진 값이면 기본값 = 자동 · 접힘 없음).
// 값 검증은 순수 함수(sanitizeUsageMode · sanitizeFoldKeys) — 저장소는 main.ts 만 만진다. 선언은 첫 최상위 renderUsageBar() 호출보다 앞이어야 한다(TDZ 면 패널이 빈 채로 남는다).
const USAGE_MODE_KEY = "cys-usage-mode";
const USAGE_FOLD_KEY = "cys-usage-fold";
let usageMode: UsageViewMode = "auto";
try {
  usageMode = sanitizeUsageMode(localStorage.getItem(USAGE_MODE_KEY));
} catch {
  /* 저장소 차단 — 자동으로 시작 */
}
let usageFolded: Set<string> = new Set();
try {
  usageFolded = sanitizeFoldKeys(JSON.parse(localStorage.getItem(USAGE_FOLD_KEY) || "[]"));
} catch {
  /* 저장소 차단·깨진 JSON — 접힘 없음으로 시작 */
}

/** 계정 사용량 공유 fetcher — 사이드바 10초 틱(void)과 Control Center Live(force·await) 두 곳에서만 부른다.
 *  어떤 오류도 던지지 않는다(표시 전용 — 호출측 틱·CC 갱신으로 새지 않게). */
async function refreshAccountsShared(force: boolean): Promise<void> {
  try {
    const now = Date.now();
    if (started && acctStartedAtMs === null) acctStartedAtMs = now;
    const go = shouldFetchAccounts(now, {
      started,
      startedAtMs: acctStartedAtMs,
      lastAttemptAtMs: acctLastAttemptAtMs,
      force,
      graceMs: ACCT_BOOT_GRACE_MS,
      minIntervalMs: ACCT_SIDEBAR_MIN_MS,
    });
    if (!go) return;
    if (!claimFlight(ACCT_FLIGHT_KEY)) return; // 직전 조회가 아직 안 끝났다 — 쌓지 않는다
    acctLastAttemptAtMs = now;
    try {
      const call = invoke("usage_accounts_all");
      releaseFlightWhenSettled(ACCT_FLIGHT_KEY, call);
      const r = (await rpcT(call, T_ACCT)) as { accounts?: unknown } | null;
      ccAccounts = Array.isArray(r?.accounts) ? (r!.accounts as any[]) : [];
      acctOkAtMs = Date.now();
      acctFailStreak = 0;
    } catch {
      acctFailStreak++; // 직전 스냅샷 유지 — 3회 연속이면 패널이 '데몬 응답 없음 — HH:MM 기준 값'
    }
    renderUsageBar();
  } catch {
    /* 표시 전용 — 삼킨다 */
  }
}

function setUsageCollapsed(v: boolean): void {
  usageCollapsed = v;
  try {
    localStorage.setItem(USAGE_COLLAPSED_KEY, v ? "1" : "0");
  } catch {
    /* 저장소 차단 — 이번 실행 동안만 유지 */
  }
  renderUsageBar();
}

/** 보기 방식을 바꾸고 저장한다(자동 → 모두 → 하나). 저장이 막혀도 이번 실행 동안은 유지된다. */
function setUsageMode(m: UsageViewMode): void {
  usageMode = m;
  try {
    localStorage.setItem(USAGE_MODE_KEY, m);
  } catch {
    /* 저장소 차단 — 이번 실행 동안만 유지 */
  }
  renderUsageBar();
}
/** 제공자 묶음 하나의 접힘을 뒤집고 저장한다. */
function toggleUsageFold(key: string): void {
  if (!key) return;
  if (usageFolded.has(key)) usageFolded.delete(key);
  else usageFolded.add(key);
  try {
    localStorage.setItem(USAGE_FOLD_KEY, JSON.stringify([...usageFolded]));
  } catch {
    /* 저장소 차단 — 이번 실행 동안만 유지 */
  }
  renderUsageBar();
}

/** #wsbar-usage 렌더 — 모델(usagebar.ts)을 textContent 로만 옮긴다. 머리(접기 버튼)는 한 번 만들고 재사용해
 *  10초마다 다시 그려도 키보드 포커스가 날아가지 않는다. 어떤 오류도 삼킨다(표시 전용). */
function renderUsageBar(): void {
  try {
    const host = document.getElementById("wsbar-usage");
    if (!host) return;
    let head = host.querySelector(".usage-head") as HTMLButtonElement | null;
    let body = host.querySelector(".usage-body") as HTMLElement | null;
    if (!head || !body) {
      usageBodySig = ""; // 칸을 새로 만들면 본문도 반드시 다시 그린다
      host.replaceChildren();
      head = document.createElement("button");
      head.type = "button";
      head.className = "usage-head";
      const chev = document.createElement("span");
      chev.className = "usage-chev";
      chev.setAttribute("aria-hidden", "true");
      const title = document.createElement("span");
      title.className = "usage-title";
      title.textContent = "사용량";
      const sum = document.createElement("span");
      sum.className = "usage-sum";
      head.append(chev, title, sum);
      head.addEventListener("click", () => setUsageCollapsed(!usageCollapsed));
      // ★0.14.44(D1) 보기 방식 전환 단추 — 머리줄 단추의 **형제**(단추 안에 단추를 넣지 않는다 · 같은 줄이라 높이를 더 쓰지 않는다).
      const modeBtn = document.createElement("button");
      modeBtn.type = "button";
      modeBtn.className = "usage-mode";
      modeBtn.addEventListener("click", () => setUsageMode(nextUsageMode(usageMode)));
      const headRow = document.createElement("div");
      headRow.className = "usage-headrow";
      headRow.append(head, modeBtn);
      body = document.createElement("div");
      body.className = "usage-body";
      host.append(headRow, body);
    }
    const model = buildUsageBarModel(
      ccAccounts,
      Date.now() / 1000,
      { everOk: acctOkAtMs !== null, failStreak: acctFailStreak, okAtSec: acctOkAtMs === null ? null : acctOkAtMs / 1000 },
      ccAcctLabel, // 🔒 가림(CC 와 같은 키 cys-cc-acct-redact) — 이메일은 툴팁과 겹침 꼬리표에만 나온다(꼬리표도 이 가림을 거친다)
      ccAcctRedact, // 🔒 가림이면 툴팁의 설정 폴더도 끝 이름만(윈도우 절대경로의 OS 사용자명 — 리뷰1 M9)
      usageHidden, // ★0.14.43 뷰어별 숨김 계정 — 후보·줄·요약에서 뺀다(저장소는 main.ts 만 읽는다)
      { mode: usageMode, fontScale: Number(document.documentElement.style.getPropertyValue("--wsbar-font")) || 1, folded: usageFolded }, // ★0.14.44 D1 보기 방식 · 글자 배율(사이드바 배율 변수) · 묶음 접기
    );
    // 머리줄은 값이 바뀔 때만 건드린다(같은 값 재대입도 호버 중인 요소의 텍스트 노드를 갈아 끼운다).
    const setText = (el: HTMLElement, t: string) => {
      if (el.textContent !== t) el.textContent = t;
    };
    head.setAttribute("aria-expanded", usageCollapsed ? "false" : "true");
    const headTitle = `계정별 5시간·7일 한도 사용률 — 눌러서 ${usageCollapsed ? "펼치기" : "접기"}. 자세히는 Control Center > Live.`;
    if (head.title !== headTitle) head.title = headTitle;
    setText(head.querySelector(".usage-chev") as HTMLElement, usageCollapsed ? "▸" : "▾");
    const sumEl = head.querySelector(".usage-sum") as HTMLElement;
    // 조회 연속 실패면 요약 줄에도 표시한다(접힌 채로도 보이게) — 첫 조회 전 실패는 headline 자체가 "응답 없음"이다.
    setText(sumEl, model.footer && model.headline !== "응답 없음" ? `${model.headline} · 응답 없음` : model.headline);
    // ★0.14.43: 요약 줄 색 = 줄에 실린 값들의 최고 심각도(headlineSev) — 제공자별 약식이면 요약에 실린 값들(오래됨 `?` 제외 · R1F-UB S2 m-3), 아니면 주 계정 창들(오래된 값이면 ""). 응답 없음 경고(warn)와 같은 칸을 쓰되 crit 가 이긴다.
    sumEl.classList.toggle("warn", !!model.footer || model.headlineSev === "warn");
    sumEl.classList.toggle("crit", model.headlineSev === "crit");
    // 제공자별 약식(`C 5h12%·7d30% │ X 7d50%`)이면 풀이를 툴팁으로 — 없으면 title 제거(머리 단추 자체의 title 이 보이게).
    if (model.headlineTitle) {
      if (sumEl.title !== model.headlineTitle) sumEl.title = model.headlineTitle;
    } else if (sumEl.hasAttribute("title")) sumEl.removeAttribute("title");
    // ★0.14.44 D1 전환 단추 — 지금 방식을 글자로(자동·모두·하나). 값이 바뀔 때만 건드린다.
    const modeBtnEl = host.querySelector(".usage-mode") as HTMLButtonElement | null;
    if (modeBtnEl) {
      setText(modeBtnEl, USAGE_MODE_LABEL[model.mode]);
      const modeTip = `보기 방식: ${USAGE_MODE_LABEL[model.mode]} — 눌러서 ${USAGE_MODE_LABEL[nextUsageMode(model.mode)]}(으)로 바꿉니다. 자동 = 계정이 적으면 모두, 많으면 제공자별로 묶어서 · 모두 = 전 계정 막대 · 하나 = 주 계정 1개`;
      if (modeBtnEl.title !== modeTip) modeBtnEl.title = modeTip;
    }
    host.classList.toggle("collapsed", usageCollapsed);
    body.hidden = usageCollapsed;
    const sig = JSON.stringify(model);
    if (sig === usageBodySig) return; // 본문 모델이 직전과 같다 — 다시 만들지 않는다(호버 툴팁 유지 · 리뷰1 M5)
    const kids: HTMLElement[] = [];
    const el = (cls: string, text: string, title?: string): HTMLElement => {
      const d = document.createElement("div");
      d.className = cls;
      d.textContent = text;
      if (title) d.title = title;
      return d;
    };
    // '사용 중' 표식(0.14.43) — 주 계정은 배지(`● 사용 중`), 다른 줄은 라벨 앞 점(`●`). 둘 다 textContent·같은 툴팁.
    const inUseMark = (cls: string, text: string): HTMLElement => {
      const s = document.createElement("span");
      s.className = cls;
      s.textContent = text;
      s.title = USAGE_INUSE_TIP;
      return s;
    };
    // ★0.14.44(D1·D2) 막대 상자 하나 — 모든 상자가 같은 DOM 꼴(이름 줄 · 5시간/7일 막대 · 리셋 시각 · 소진 예상)이라 제공자가 달라도 높이가 같다.
    const boxEl = (p: UsagePrimary): HTMLElement => {
      const box = el("usage-primary" + (p.fresh.level === "stale" ? " dim" : ""), "", p.tooltip);
      // 계정 이름 옆 '● 사용 중' 배지(in_use === true 일 때만). 이름은 줄어들고(말줄임) 배지는 늘 보인다.
      const acctRow = el("usage-acct", "");
      const acctName = document.createElement("span");
      acctName.className = "usage-acct-name";
      acctName.textContent = p.label;
      acctRow.appendChild(acctName);
      if (p.inUse) acctRow.appendChild(inUseMark("usage-inuse", "● 사용 중"));
      box.appendChild(acctRow);
      for (const w of p.windows) {
        const row = el("usage-win", "");
        const lab = document.createElement("span");
        lab.className = "usage-win-lab";
        lab.textContent = w.label;
        const pct = document.createElement("span");
        pct.className = "usage-win-pct" + (w.sev ? ` ${w.sev}` : "");
        pct.textContent = w.text;
        const rs = document.createElement("span");
        rs.className = "usage-win-reset";
        rs.textContent = w.resetText;
        row.append(lab, pct, rs);
        box.appendChild(row);
        const gauge = el("usage-gauge", "");
        const fill = document.createElement("span");
        fill.className = "usage-gauge-fill" + (w.sev ? ` ${w.sev}` : "");
        fill.style.width = `${w.pct ?? 0}%`;
        gauge.appendChild(fill);
        box.appendChild(gauge);
      }
      if (p.fresh.note) box.appendChild(el("usage-note", p.fresh.note));
      if (p.exhaust) box.appendChild(el("usage-exhaust", p.exhaust));
      return box;
    };
    // 한 줄형(자동 방식 ∧ 글자 배율 1.6 이상) — 게이지 없이 이름과 두 창의 값만. 사용 중 표지는 줄과 같은 점.
    const compactEl = (p: UsagePrimary): HTMLElement => {
      const row = el("usage-other" + (p.fresh.level === "stale" ? " dim" : ""), "", p.tooltip);
      const lab = document.createElement("span");
      lab.className = "usage-other-lab";
      if (p.inUse) lab.appendChild(inUseMark("usage-inuse-dot", "●"));
      lab.appendChild(document.createTextNode(p.label));
      const txt = document.createElement("span");
      txt.className = "usage-other-txt";
      const vals = p.windows.map((w) => `${w.label} ${w.text}`).join(" · ");
      txt.textContent = p.fresh.note && p.fresh.level !== "fresh" ? `${vals} (${p.fresh.note})` : vals;
      row.append(lab, txt);
      return row;
    };
    // 계정 한 줄(관측 줄 · 관측 전 줄 · 묶음 안의 줄 공용) — 관측 전 계정도 한 줄씩(0.14.42 — 개수로 접지 않는다). 값 대신 "관측 전·관측 실패 · 사유".
    const lineEl = (o: UsageLine): HTMLElement => {
      const row = el("usage-other" + (o.dim ? " dim" : "") + (o.unobserved ? " unobs" : ""), "", o.tooltip);
      const lab = document.createElement("span");
      lab.className = "usage-other-lab";
      if (o.inUse) lab.appendChild(inUseMark("usage-inuse-dot", "●")); // ★0.14.43 사용 중인 계정 — 라벨 앞 점
      lab.appendChild(document.createTextNode(o.label));
      const txt = document.createElement("span");
      txt.className = "usage-other-txt";
      txt.textContent = o.text;
      row.append(lab, txt);
      return row;
    };
    // ★0.14.44(D1) 상자들 — 자동 방식에서 계정이 많으면 제공자 묶음(대표 상자 + 나머지 줄 · 묶음은 접을 수 있다), 아니면 boxes 를 순서대로.
    if (model.groups.length) {
      for (const g of model.groups) {
        kids.push(model.compact ? compactEl(g.box) : boxEl(g.box));
        if (g.count > 0) {
          const gh = document.createElement("button");
          gh.type = "button";
          gh.className = "usage-group-head";
          gh.textContent = `${g.folded ? "▸" : "▾"} ${g.label} 나머지 ${g.count}개`;
          gh.title = g.folded ? "눌러서 펼치기" : "눌러서 접기";
          gh.setAttribute("aria-expanded", g.folded ? "false" : "true");
          gh.addEventListener("click", () => toggleUsageFold(g.key));
          kids.push(gh);
          if (!g.folded) {
            const gbox = el("usage-others", "");
            for (const o of g.lines) gbox.appendChild(lineEl(o));
            if (g.moreCount) gbox.appendChild(el("usage-more", `외 ${g.moreCount}개 — Control Center > Live`, g.moreTooltip));
            kids.push(gbox);
          }
        }
      }
    } else {
      for (const p of model.boxes) kids.push(model.compact ? compactEl(p) : boxEl(p));
    }
    if (model.message) kids.push(el("usage-msg", model.message));
    if (model.others.length || model.moreCount || model.unobservedFold) {
      const box = el("usage-others", "");
      for (const o of model.others) box.appendChild(lineEl(o));
      // ★0.14.43 줄 상한에 잘려 나간 관측 전 계정 — 개수로만 사라지지 않게 라벨을 나열한 접힘 줄(툴팁 = 전체 나열). '외 N개' 줄 앞.
      if (model.unobservedFold) {
        const row = el("usage-other unobs dim", "", model.unobservedFold.tooltip);
        const txt = document.createElement("span");
        txt.className = "usage-other-txt usage-fold";
        txt.textContent = model.unobservedFold.text;
        row.appendChild(txt);
        box.appendChild(row);
      }
      // 잘려 나간 **관측 줄** 수 — 툴팁에 그 라벨들(관측 전 계정은 위 접힘 줄이 맡는다).
      if (model.moreCount) box.appendChild(el("usage-more", `외 ${model.moreCount}개 — Control Center > Live`, model.moreTooltip));
      kids.push(box);
    }
    if (model.footer) kids.push(el("usage-foot", model.footer));
    // ★0.14.43 숨긴 계정이 있으면 본문 끝에 한 줄 — 다시 보이게 하는 곳(Control Center > Live 계정 표의 '보이기')을 알린다.
    if (model.hiddenCount > 0) kids.push(el("usage-hidden", `숨김 ${model.hiddenCount}계정 — Control Center > Live 에서 다시 보이기`));
    body.replaceChildren(...kids);
    usageBodySig = sig; // 다 그린 뒤에만 기록 — 중간에 던지면 다음 호출이 다시 그린다
  } catch {
    /* 표시 전용 — 사이드바 틱·CC 갱신으로 새지 않는다 */
  }
}

// 승인 대기 건수 배지 — 상단 Control Center 버튼 + 편입된 '승인 Feed' 탭 둘 다 갱신.
function updatePendingBadges(n: number) {
  if (alertsQuiet("pendingBadges")) return; // ★TOAST: Control Center 버튼·Feed 탭의 승인 대기 건수 배지는 경보 표시라 끈다(카드·버튼 면은 남는다)
  for (const id of ["cc-pending-badge", "cc-feed-tabbadge"]) {
    const b = document.getElementById(id);
    if (!b) continue;
    b.hidden = n === 0;
    b.textContent = String(n);
  }
}

// ws별 고유색 (id 기반 — 세션 복원에도 같은 ws는 같은 색)
const WS_COLORS = ["#2f81f7", "#3fb950", "#d29922", "#f85149", "#a371f7", "#db61a2", "#39c5cf", "#e3b341"];

// ---------- ★0.14.45 부서 카드 노드별 계정 줄 ----------
// 판정·표기는 seatacct.ts(순수 · seatacct.test.ts), 여기는 배선이다. 재료는 org.status 10초 틱이 적는 seatAccts 와
// 사용량 패널이 이미 가진 계정 행(ccAccounts) — 새 RPC·타이머 0. 이름은 사용량 패널과 같은 규칙(accountCardLabels =
// accountDisplayLabels 의 카드판)으로 짓되, 겹침 꼬리표는 🔒 상태와 무관하게 **언제나 가린 형**(#hash6)이다(C1 — 카드 본문에
// 이메일 원문이 나오는 경로 0 · 이메일은 툴팁만).
function wsAcctIndex(): AcctIndex {
  const all = (Array.isArray(ccAccounts) ? ccAccounts : []).filter((a) => a && typeof a === "object") as AcctRow[];
  const visible = all.filter((a) => !usageHidden.has(acctKey(a))); // 패널에 보이는 계정끼리 겹침 꼬리표를 정한다(패널과 같은 이름)
  return buildAcctIndex(all, accountCardLabels(visible, ccHash6));
}
// ★(C2) 탭 한 번 그리기(renderWsTabs)당 계정 표는 한 번만 만든다 — buildTab 은 탭마다 불리므로 종전엔 탭 수만큼 다시 만들었다.
//   renderWsTabs 밖에서 buildTab 이 불리면(지금은 없음 — 호출부 둘 다 renderWsTabs 안) 그때만 폴백으로 새로 만든다.
let wsAcctIdxForRender: AcctIndex | null = null;
function wsAcctIndexCached(): AcctIndex {
  return wsAcctIdxForRender ?? wsAcctIndex();
}
function wsSeatAccts(ws: Workspace): { sid: number; sig: SeatAcctSig | undefined }[] {
  return collectSids(ws.tree).map((sid) => ({ sid, sig: seatAccts.get(`${ws.socket}#${sid}`) }));
}
function buildWsAcctLine(ws: Workspace): HTMLElement | null {
  try {
    const groups = buildWsAccountGroups(wsSeatAccts(ws), wsAcctIndexCached(), ccAcctLabel, ccAcctRedact, Date.now(), SIG_STALE_MS_UI);
    if (!groups.length) return null;
    const line = document.createElement("div");
    line.className = "ws-accts";
    for (const g of groups) {
      const chip = document.createElement("span");
      chip.className = "ws-acct" + (g.unknown ? " unknown" : "");
      chip.title = g.title;
      const name = document.createElement("span");
      name.className = "ws-acct-name";
      name.textContent = g.label;
      const roles = document.createElement("span");
      roles.className = "ws-acct-roles";
      roles.textContent = g.roles.join("·");
      chip.append(name, roles);
      line.appendChild(chip);
    }
    return line;
  } catch {
    return null;
  }
}

function renderWsTabs() {
  const bar = document.getElementById("ws-tabs")!;
  // ★S1 수정3(오너 2026-11-22 「이름바꾸기가 너무 빨리 닫혀버린다」): 이 함수는 탭 목록을 통째로 지우고 다시 짓는다.
  //   좌석 상태 이벤트·승인/피드 이벤트·10초 타이머가 refreshSidebarStatus 를 거쳐 여기를 부르므로, 가드가 없으면
  //   주인이 이름을 치는 칸이 1초에도 여러 번 버려졌다. 고치는 중이면 다시 짓지 않는다 — 이름이 끝나면(확정·취소)
  //   그 끝이 render() 를 불러 밀린 신호를 한 번에 반영한다. 낡은 표식은 막지 않는다(inlinerename.ts 불변식 1).
  if (renameBlocksRebuild(bar, document.activeElement, document.hasFocus())) return;
  bar.innerHTML = "";
  // ★(C2) 계정 표는 이 렌더에서 한 번 — 실패해도 탭은 그대로(계정 줄만 빠진다 · buildWsAcctLine 의 try 가 받는다).
  try {
    wsAcctIdxForRender = wsAcctIndex();
  } catch {
    wsAcctIdxForRender = null;
  }
  // 06: 2계층 tier 정렬 — pinned 그룹 → unpinned 그룹 → ungrouped ws(배열 순서). 시각 순서≠배열 순서이므로
  // 탭 핸들러는 캡처 idx 대신 workspaces.indexOf(ws)로 활성 비교/전환(stale idx 회피, close 핸들러 패턴 일치).
  // 06: 멤버0 그룹은 렌더에서 제외(유령 헤더 차단 · 적대검증 교정 — saveLayout이 모듈 상태도 청소).
  const hasMembers = (g: GroupMeta) => workspaces.some((w) => !w.pending && w.groupId === g.id);
  const pinnedG = groups.filter((g) => g.pinned && hasMembers(g));
  const unpinnedG = groups.filter((g) => !g.pinned && hasMembers(g));
  for (const g of [...pinnedG, ...unpinnedG]) bar.appendChild(buildGroupSection(g));
  for (const ws of workspaces.filter((w) => !w.pending && w.groupId == null)) bar.appendChild(buildTab(ws));
  wsAcctIdxForRender = null; // (C2) 렌더 밖에서는 캐시를 쓰지 않는다(다음 렌더가 새로 만든다)
}

// 06: ws 1행 탭 DOM 생성(기존 renderWsTabs forEach 본문을 외과적으로 추출 — idx→workspaces.indexOf(ws)만 치환).
function buildTab(ws: Workspace): HTMLElement {
  const color = WS_COLORS[ws.id % WS_COLORS.length];
  const tab = document.createElement("div");
  tab.className = "ws-tab" + (workspaces.indexOf(ws) === activeWs ? " active" : "");
  tab.dataset.wsId = String(ws.id); // 드래그 히트테스트용(startWsDrag)
  tab.style.borderLeftColor = color; // ws 고유색은 좌측 바 (사이드바 항목 식별)
  const titleRow = document.createElement("div");
  titleRow.className = "ws-title-row";
  const label = document.createElement("span");
  label.className = "ws-name";
  label.textContent = deptPlaceholderLabel(ws); // WP-10: pending이면 "부서 제작 중…" (멈춘 줄 오해 방지)
  const close = document.createElement("span");
  close.className = "ws-close";
  close.textContent = "×";
  close.title = "완전 삭제 — 클릭하면 확인 창이 열립니다 (부서면 데몬 종료·부활 차단 포함)";
  titleRow.append(label, ...(ws.seat ? [] : [close])); // ★P17: a seat tab has no close control (its pane closes by the base's pane-level routes)
  // WP-10: 부서 준비 중 탭엔 스피너 글리프를 라벨 앞에 붙이고 aria-busy 로 진행을 알린다(CSS가 회전·정지 담당).
  if (ws.pending) {
    const spin = document.createElement("span");
    spin.className = "ws-tab-spinner";
    spin.setAttribute("aria-hidden", "true");
    titleRow.prepend(spin);
    tab.setAttribute("aria-busy", "true");
  }
  // ★G4(2026-09-17 10라운드 · opus 9R minor): 삭제 중(stop 대기) 탭도 같은 축으로 진행을 표시한다.
  // 탭 닫기는 자기 close 엘리먼트에 직접 걸지만(그 핸들러가 되돌린다) **그룹 삭제**는 탭을 다시 그리지
  // 않으면 N×T_STOP 동안 아무 표식이 없어 '멈춘 줄'로 읽힌다. 표시와 입양 가드가 같은 플래그를 보게 둔다.
  if (ws.deleting) {
    close.textContent = "…";
    close.style.pointerEvents = "none";
    tab.setAttribute("aria-busy", "true");
  }
  // 승인 대기 배지(B3): 중복 표시 방지 위해 활성 ws 행에만 1개 노출.
  if (pendingApprovals > 0 && workspaces.indexOf(ws) === activeWs && !alertsQuiet("sidebarBadge")) {
    const badge = document.createElement("span");
    badge.className = "ws-approve-badge";
    badge.textContent = `⚠${pendingApprovals}`;
    titleRow.append(badge);
  }
  // 서브라인: pane 수 + 대표 pane 제목 (항목 가독성)
  const sids = collectSids(ws.tree);
  const firstTitle =
    panes.get(paneKey(sids[0] ?? -1, ws.socket))?.titleEl.textContent ?? "";
  const sub = document.createElement("span");
  sub.className = "ws-sub";
  if (ws.pending) {
    sub.textContent = "부서 데몬 시작 중…";
    sub.classList.add("ws-sub-pending");
  } else {
    // 노드 신호 집계(B3): 상태 dot + worst CTX% + idle + dead 카운트. pane 수·title 표시는 보존.
    // ★0.14.41(U12·U4-A5①): 판정은 seatsig.ts 한 벌 — 신호 없음·낡음(>3×주기)은 회색 '미확인', 이름표만 남은
    //   빈 자리는 ○, 초록은 신선한 신호가 전부 산 좌석일 때만. 판정 예외는 회색으로 접혀 탭 바를 멈추지 않는다.
    const sum = summarizeWsSigsSafe(
      sids.map((id) => nodeSig.get(`${ws.socket}#${id}`)),
      Date.now(),
      SIG_STALE_MS_UI,
    );
    const dot = document.createElement("span");
    dot.className = "ws-dot " + sum.dot;
    // ★TOAST: 상태 점·사망/CTX/유휴 비트·심각도 색은 자발적 경보 표시라 끈다(판정 sum 은 그대로 계산 — 데이터는 흐른다). 탭에는 pane 수·대표 제목만 남는다.
    const wsQuiet = alertsQuiet("wsDot");
    if (!wsQuiet) sub.appendChild(dot);
    if (sum.title && !wsQuiet) sub.title = sum.title;
    const txt = document.createElement("span");
    const subBits = wsSubBits(sum, firstTitle);
    txt.textContent = (wsQuiet ? subBits.slice(0, firstTitle ? 2 : 1) : subBits).join(" · ");
    if (wsQuiet) {
      /* 심각도 색 없음 */
    } else if (sum.worst >= 80) txt.className = "sev-crit";
    else if (sum.worst >= 60) txt.className = "sev-warn";
    sub.appendChild(txt);
  }
  tab.append(titleRow, sub);
  // ★0.14.45 노드별 계정 줄(같은 계정을 쓰는 노드는 한 묶음 · 이메일은 툴팁에만 · 모르면 '계정 미확인'). 실패해도 탭은 그대로.
  const acctLine = ws.pending ? null : buildWsAcctLine(ws);
  if (acctLine) tab.appendChild(acctLine);
  tab.addEventListener("mousedown", (e) => {
    // 우클릭은 전환하지 않음 — render()가 탭 DOM을 재생성하면 컨텍스트 메뉴가 죽은 엘리먼트를 잡는다
    if (e.button !== 0 || e.target === close) return;
    if ((e.target as HTMLElement)?.isContentEditable) return; // rename 편집 중엔 전환·드래그 금지
    const i = workspaces.indexOf(ws); // 그룹 재배열로 시각 순서≠배열 순서 — 실시간 위치로 전환
    if (i !== activeWs) {
      activeWs = i;
      render();
      const first = collectSids(current().tree)[0];
      if (first != null) setFocus(first);
    }
    startWsDrag(e, ws.id); // 4px 임계 초과 시에만 재정렬 드래그(단순 클릭은 위 전환만)
  });
  const startRename = () => {
    // WKWebView에서 prompt()는 무동작 — 인라인 편집
    // ★S1 수정3: 끝내는 것은 주인뿐이다(Enter · 앱 안 다른 곳 클릭 = 확정 / Escape = 취소). 재렌더·상태 이벤트·
    //   터미널 포커스·창이 뒤로 가는 것은 끝내지 못한다 — 규칙의 정의처는 inlinerename.ts.
    // ★카드는 renderWsTabs 마다 **새로 지어진다**. 우클릭 메뉴가 떠 있는 사이 목록이 다시 지어지면 메뉴가 쥔 이 클로저의
    //   label 은 화면에서 떨어진 옛 칸이라, 「이름 변경」을 눌러도 아무 칸도 열리지 않았다(오너의 「변경하기도 전에 끝난다」 ·
    //   정식 0.15.1 실측 fix3/vm/RED-0151-REAL-APP.md run 3). 그때는 같은 워크스페이스의 **지금 화면에 있는** 이름 칸에서 연다.
    const el = label.isConnected ? label : liveWsNameLabel(ws.id);
    if (!el || el.isContentEditable) return; // 카드가 없거나 · 이미 고치는 중(더블클릭·메뉴 중복)
    const shownAtStart = (el.textContent ?? "").trim();
    beginInlineRename(el, {
      windowFocused: () => document.hasFocus(),
      later: (fn) => void setTimeout(fn, 0),
      selectAll: () => window.getSelection()?.selectAllChildren(el),
      onDone: (commit, name) => {
        // 아무것도 바꾸지 않고 끝낸 것(글자가 열 때와 같다)은 취소와 같다 — 이름도 표식도 건드리지 않는다. 그러지 않으면
        //   자리표시 이름(non title · dept-9)의 카드를 열었다 닫기만 해도 「주인이 정한 이름」으로 굳어 부서 표시명이 돌아오지 않는다.
        if (commit && name !== shownAtStart) {
          ws.name = name || UNTITLED; // 이름을 지우면 미정 표시로 복귀
          // ★S1 수정3(판정 02): 주인이 직접 정한 이름이라는 표식 — 기동 복원이 자리표시와 **모양이 같은** 이름
          //   (dept-9 · … · non title · ws 3)을 레지스트리 표시명으로 덮지 않게 한다. 이름을 비운 것은 종전 규칙
          //   그대로(표식 없음 → 다음 기동에 부서 표시명으로 회복).
          if (name) ws.nameByUser = true;
          else delete ws.nameByUser;
        }
        render(); // 확정·취소 모두 — 고치는 동안 밀린 탭 신호를 여기서 한 번에 반영한다
        restorePaneFocusAfterRename();
      },
    });
  };
  label.addEventListener("dblclick", startRename);
  tab.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    showCtxMenu(e.clientX, e.clientY, [
      { label: "이름 변경", action: startRename },
      ...(ws.seat ? [] : wsGroupCtxItems(ws)), // 06: 그룹 만들기/넣기/빼기 (★P17: a seat tab is rename-only)
      // ★기능2: 부서 탭에만 — 대화기억까지 격리하고 부활을 영구 차단하는 완전 삭제(기존 2-click close 무접촉).
      ...(ws.socket && !ws.seat ? [{ label: "완전 삭제(부활 차단)", action: () => purgeDept(ws) }] : []),
    ]);
  });
  close.addEventListener("click", async () => {
    const socket = ws.socket;
    // ★완전 삭제 확인(오너 2026-07-15 — 발견 불가 UX 수리): 숨은 2-click 무장 패턴을 설명형
    // 확인 다이얼로그로 교체(WKWebView confirm() 무동작 → 기존 confirmModal 재사용). 초보자가
    // "무엇이 어떻게 삭제되는지" 읽고 결정한다. pane 개별 ×(저위험)는 종전 2-click 유지.
    const wsName = ws.name || UNTITLED;
    const ok = await confirmModal(
      ws.socket ? `부서 "${wsName}" 완전 삭제` : `워크스페이스 "${wsName}" 완전 삭제`,
      (ws.socket
        ? "이 부서의 pane(에이전트 세션)이 전부 종료되고 부서 데몬도 종료됩니다. 삭제 의도가 기록되어 " +
          "앱을 재시작해도 부활하지 않습니다."
        : "이 워크스페이스의 pane(에이전트 세션)이 전부 종료되고 탭이 제거됩니다.") +
        "\n\n완전히 삭제하시겠습니까?",
      "삭제",
    );
    if (!ok) return;
    // ★I2(2026-09-17 13라운드 · opus 11R minor m1): '삭제 중'은 **확인 직후**에 선다.
    //   종전에는 stop 직전에야 섰는데, 회수 대상 sid 스냅샷(collectSids)은 그보다 앞에서 떠지고
    //   그 뒤 `await invoke("close_surface"…)` 루프가 sid 마다 이벤트 루프를 놓는다. 그 사이 3초 입양
    //   틱이 잔여 role surface 를 이 탭에 붙이면 그 sid 는 스냅샷에 없어 destroyPaneRuntime 을 못 거치고,
    //   탭이 splice 될 때 런타임만 남는다(입양 1건당 누수 1건). 묘비 기록 왕복(list_depts · T_REG)까지
    //   같은 축으로 덮으려면 게이트는 확인 직후여야 한다. 가드 자체(refreshPaneTitles 의 `!w.deleting`)는
    //   그대로다 — 바뀌는 것은 **세우는 시점**과 **해제 지점의 수**(아래 finally 하나)뿐이다.
    ws.deleting = true;
    close.textContent = "…";
    close.style.pointerEvents = "none";
    tab.setAttribute("aria-busy", "true");
    // ★P17: the last ordinary tab of a department takes the department's seat tabs with it (same guard flag; released in the finally below).
    const seats = !!socket && !workspaces.some((w) => w !== ws && !w.seat && w.socket === socket) ? takeSeatTabs(socket) : [];
    try {
      // ★WP-3 의도 선기록(제1행위): teardown 이전에 base 데몬에 dept 묘비 기록 — 이후 체인이
      // 무음 실패해도 재시작 부활을 차단한다. 실패=가시화(같은 탭 재삭제가 재시도 — 무음 삼킴 금지).
      let tombRecorded = false; // ★D1: 아래 종료 실패 문구가 사실이 되게 — 묘비 기록 성공 여부를 기억한다
      if (socket) {
        try {
          // ★G3-b(2026-09-17 10라운드 · codex 5차 ④): 묘비에 넣는 이름은 **해소된 이름**(등재 키 우선)이다 —
          //   종전에는 Rust dept_tombstone_by_socket 이 소켓 파서(dept_name_from_socket)로 이름을 뽑아
          //   기록했고(main.rs:5069), 복원 판독은 deptLaunchName(등재 키 우선)으로 찾았다. 등재 `dept-2` ·
          //   저장 소켓 `\\.\pipe\cys-dept-DEPT-2`(같은 파이프)에서 기록자는 `DEPT-2`, 판독기는 `dept-2` 를
          //   보므로 **지운 부서가 다음 기동에 되살아났다**. 기록자와 판독기가 같은 식별자를 쓰게 한다.
          //   이름을 못 구하면 null 을 넘겨 Rust 가 종전대로 소켓에서 파생한다(동작 후퇴 없음).
          const tombName = await resolveDeptLaunchName(socket, async () => {
            const r = (await rpcT(invoke("list_depts"), T_REG)) as { depts?: Record<string, { socket?: string }> };
            return r.depts ?? {};
          });
          await invoke("dept_tombstone_by_socket", { socket, name: tombName.name });
          tombRecorded = true;
        } catch (e) {
          toast("watchdog", "부서 삭제 의도 기록 실패", `${e} — 삭제는 계속 진행되나 재시작 시 부활할 수 있습니다. 같은 탭을 다시 삭제하면 재시도됩니다.`);
        }
      }
      const closeFailures: string[] = [];
      for (const sid of [...collectSids(ws.tree), ...seats.flatMap((t) => collectSids(t.tree))]) {
        try {
          await closePane(sid, socket);
        } catch (e) {
          closeFailures.push(`surface:${sid}: ${String(e).slice(0, 200)}`);
        }
      }
      if (closeFailures.length) {
        toast("watchdog", "부서 삭제 일부 실패",
          `${closeFailures.join(" · ").slice(0, 600)} — 실패한 pane과 탭은 보존됩니다. ` +
          (tombRecorded ? "삭제 의도는 기록되어 있습니다. " : "삭제 의도 기록은 확인되지 않았습니다. ") +
          "탭에서 다시 시도하세요.");
        render();
        return; // A refused pane cannot be bypassed by stopping its daemon.
      }
      if (workspaces.indexOf(ws) < 0) { render(); return; } // 이미 제거된 ws 재클릭 — no-op
      // 부서 데몬 teardown은 '그 socket을 쓰는 마지막 탭'일 때만(중복 탭 잔존 시 다른 탭 보호).
      // ★자기 자신은 아직 목록에 있다 — splice 를 종료 뒤로 미뤘으므로 `w !== ws` 로 제외하고 센다.
      const stillUsed = !!socket && workspaces.some((w) => w !== ws && !w.seat && w.socket === socket); // ★P17: owner = ordinary tabs only
      // socket 기준 teardown(order 8) — ws rename으로 name↔socket이 끊겨도 정확히 종료.
      // ★D1(2026-09-17 4라운드 · codex 2차 ③): Rust stop_dept_daemon_by_socket 이 spawn·join 실패와 비0 rc 를 Err 로
      //   전달한다. rc 10(레지스트리 판독 실패)은 kill 도 등재 제거도 확인되지 않은 '종료 완료 미확인'이다.
      // ★F3(2026-09-17 8라운드 · 단순화): 그래서 **낙관적 splice 금지** — 종료가 확인된 뒤에 탭을 지운다.
      //   종전 순서(splice → down)는 down 이 rc 10 으로 끝나면 살아 있는 데몬의 탭만 사라졌고, 묘비가 탭
      //   재생성을 막는 동안 그 데몬을 다시 볼 주체가 없었다(codex 3차 ②). 탭을 남기면 **다음 기동의 탭 기반
      //   복원 정리**(묘비 판정 → down 재시도)가 그대로 재시도 주체가 된다 — 등재를 훑는 별도 reaper 가 필요 없고,
      //   그 reaper 가 탭 없는 부서까지 죽이던 결함(codex 4차 major 1·2)도 생기지 않는다.
      //   판정(성공/실패 후 탭 상태·문구)은 순수부 deptCloseAfterStop 이 낸다 — 여기는 배선이다.
      let stopped: DeptStopResult = "not-needed";
      let stopErr = "";
      if (socket && !stillUsed) {
        // ★G4+I2: 진행 표시(…·aria-busy)와 입양 가드(`deleting`)는 **확인 직후**에 이미 서 있다 —
        //   여기서 다시 세우지 않는다(해제는 이 핸들러의 finally 한 곳뿐이다).
        try {
          await rpcT(invoke("stop_dept_daemon_by_socket", { socket }), T_STOP);
          stopped = "ok";
        } catch (e) {
          stopped = "failed";
          stopErr = String(e);
        }
      }
      const verdict = deptCloseAfterStop({ stop: stopped, tombRecorded, error: stopErr });
      if (!verdict.removeTab) {
        // 탭 유지 = 재시도 손잡이. pane 은 이미 닫았으므로 트리는 비운다(죽은 `surface:N (없음)` 금지 —
        // idle 패널이 받는다). 같은 탭을 다시 닫으면 이 경로가 통째로 재시도된다.
        ws.tree = null;
        ws.stopFailed = true; // ★G5: idle 패널이 '앱을 다시 켜면 준비됩니다' 대신 실제 동작을 말하게
        toast("watchdog", "부서 데몬 종료 실패", verdict.detail ?? "");
        render();
        return;
      }
      const i = workspaces.indexOf(ws); // 캡처된 idx는 stale일 수 있음 — 실시간 위치로 식별
      if (i < 0) { render(); return; } // 종료를 기다리는 사이 다른 경로가 지웠다 — no-op
      workspaces.splice(i, 1);
      if (i < activeWs) activeWs -= 1; // 활성보다 앞 탭을 닫으면 인덱스가 한 칸 당겨진다
      dropSeatTabs(seats);
      await restoreDefaultOwner(); // ★P17 R2: empty list -> a new selected tab (base); default seat tabs left without an ordinary tab -> a repair tab, selection untouched
      render();
    } finally {
      for (const t of seats) t.deleting = undefined;
      // ★I2: 모든 종료 경로(성공 splice · 종료 실패로 탭 유지 · 다른 경로가 먼저 지움 · rpc timeout ·
      //   예외)에서 **반드시** 해제한다 — 남으면 그 탭은 영구 입양 금지 + 영구 '…' 표식이 된다.
      //   저장본에는 실리지 않으므로(saveLayout 이 턴다) 다음 기동 오염은 없지만, 이 세션은 못 고친다.
      ws.deleting = undefined;
      close.textContent = "×";
      close.style.pointerEvents = "";
      tab.removeAttribute("aria-busy");
      renderWsTabs(); // 탭이 남는 갈래(종료 실패)에서 표식을 실제로 걷는다(render() 는 이미 지나갔다)
    }
  });
  return tab;
}

// 06: 그룹 섹션 = 헤더(chevron collapse·name·count·hover add) + body(collapsed면 멤버 DOM 미생성=성능 가드).
function buildGroupSection(g: GroupMeta): HTMLElement {
  const sec = document.createElement("div");
  sec.className = "ws-group" + (g.collapsed ? " collapsed" : "");
  sec.dataset.groupId = String(g.id); // 드래그 히트테스트용(startWsDrag·startGroupDrag)

  const head = document.createElement("div");
  head.className = "ws-group-head" + (g.pinned ? " pinned" : "");
  head.style.borderLeftColor = g.color || WS_COLORS[g.id % WS_COLORS.length];

  const chevron = document.createElement("span");
  chevron.className = "ws-group-chevron";
  chevron.textContent = g.collapsed ? "▸" : "▾";
  chevron.addEventListener("click", (e) => {
    e.stopPropagation();
    g.collapsed = !g.collapsed;
    render();
  });

  const name = document.createElement("span");
  name.className = "ws-group-name";
  name.textContent = g.name;
  // 헤더 이름 클릭 = anchor focus(부서 그룹) / 첫 멤버 focus(일반 그룹)
  name.addEventListener("click", () => {
    if (name.isContentEditable) return; // ★S1 수정3: 이름을 고치는 중의 클릭은 커서를 옮기는 것이다 — 워크스페이스를 바꾸지 않는다
    const anchor = anchorWsOf(g) ?? workspaces.find((w) => w.groupId === g.id);
    if (anchor) {
      activeWs = workspaces.indexOf(anchor);
      render();
      const first = collectSids(anchor.tree)[0];
      if (first != null) setFocus(first);
    }
  });

  const count = document.createElement("span");
  count.className = "ws-group-count";
  count.textContent = String(workspaces.filter((w) => !w.pending && w.groupId === g.id).length);

  const add = document.createElement("span"); // hover '+' = 이 그룹에 새 ws
  add.className = "ws-group-add";
  add.textContent = "+";
  add.title = "그룹에 워크스페이스 추가";
  add.addEventListener("click", async (e) => {
    e.stopPropagation();
    const ws = await addWorkspace();
    ws.groupId = g.id;
    render();
  });

  head.append(chevron, name, count, add);
  head.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    const t = e.target as HTMLElement;
    // 접기(chevron)·추가(+)·이름편집(rename 중)은 클릭 동작 보존 — 드래그 시작 금지
    if (t === chevron || t === add || t?.isContentEditable) return;
    startGroupDrag(e, g.id); // 4px 임계 초과 시에만 그룹 순서 드래그(단순 클릭은 name focus 보존)
  });
  head.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    showCtxMenu(e.clientX, e.clientY, groupCtxItems(g));
  });
  sec.appendChild(head);

  if (!g.collapsed) {
    const body = document.createElement("div");
    body.className = "ws-group-body";
    for (const ws of workspaces.filter((w) => !w.pending && w.groupId === g.id)) {
      const tab = buildTab(ws);
      tab.classList.add("in-group");
      body.appendChild(tab);
    }
    sec.appendChild(body);
  }
  return sec;
}

// 06: ws 우클릭 — 그룹 만들기/넣기/빼기. 모두 끝에 render() 1회(saveLayout 직접호출 금지 — render가 부른다).
function wsGroupCtxItems(ws: Workspace): { label: string; action: () => void }[] {
  const items: { label: string; action: () => void }[] = [];
  if (ws.groupId == null) {
    items.push({
      label: "새 그룹으로 묶기",
      action: () => {
        const g: GroupMeta = { id: groupCounter++, name: ws.name || "그룹", collapsed: false, pinned: false };
        groups.push(g);
        ws.groupId = g.id;
        render();
      },
    });
    for (const g of groups) {
      items.push({
        label: `“${g.name}” 그룹에 넣기`,
        action: () => {
          ws.groupId = g.id;
          render();
        },
      });
    }
  } else {
    items.push({
      label: "그룹에서 빼기",
      action: () => {
        ws.groupId = undefined;
        render(); // normalizeGroups가 멤버0 그룹 자동 제거
      },
    });
  }
  return items;
}

// 06: 그룹 헤더 우클릭 — 이름 변경/고정/해제(Ungroup)/삭제(Delete).
function groupCtxItems(g: GroupMeta): { label: string; action: () => void }[] {
  return [
    { label: "그룹 이름 변경", action: () => startGroupRename(g) },
    {
      label: g.pinned ? "고정 해제" : "맨 위 고정",
      action: () => {
        g.pinned = !g.pinned;
        render();
      },
    },
    {
      label: "그룹 해제(워크스페이스 보존)", // Ungroup — 멤버 ws는 ungrouped로 잔존
      action: () => {
        for (const w of workspaces) if (w.groupId === g.id) w.groupId = undefined;
        render(); // normalizeGroups가 멤버0 그룹 자동 제거
      },
    },
    { label: "그룹 삭제(워크스페이스 전부 닫기)", action: () => confirmDeleteGroup(g) }, // Delete(파괴적)
  ];
}

// 06: 그룹 이름 인라인 변경 — ws startRename의 contentEditable 패턴 차용(WKWebView prompt() 무동작 우회).
// 현재 렌더된 헤더의 .ws-group-name 엘리먼트를 그룹 색인으로 찾아 편집 진입.
function startGroupRename(g: GroupMeta) {
  const heads = Array.from(document.querySelectorAll<HTMLElement>("#ws-tabs .ws-group-head"));
  const renderedG = [...groups.filter((x) => x.pinned), ...groups.filter((x) => !x.pinned)];
  const idx = renderedG.indexOf(g);
  const label = idx >= 0 ? heads[idx]?.querySelector<HTMLElement>(".ws-group-name") : null;
  if (!label) return;
  // ★S1 수정3: 카드와 같은 규칙(inlinerename.ts) — 같은 #ws-tabs 안이라 같은 원인으로 닫혔다.
  if (label.isContentEditable) return; // 이미 고치는 중
  beginInlineRename(label, {
    windowFocused: () => document.hasFocus(),
    later: (fn) => void setTimeout(fn, 0),
    selectAll: () => window.getSelection()?.selectAllChildren(label),
    onDone: (commit, name) => {
      if (commit) g.name = name || "그룹"; // 이름을 지우면 기본명으로 복귀
      render();
      restorePaneFocusAfterRename();
    },
  });
}

/** 워크스페이스 카드의 이름 칸 — **지금 화면에 있는** 것(카드는 renderWsTabs 마다 새로 지어지므로 id 로 찾는다). 없으면 null. */
function liveWsNameLabel(wsId: number): HTMLElement | null {
  return document.querySelector<HTMLElement>(`#ws-tabs .ws-tab[data-ws-id="${wsId}"] .ws-name`);
}

// ★S1 수정3: 이름 바꾸기가 끝난 뒤 키보드를 포커스 pane 에 돌려준다. 고치는 동안에는 setFocus 가 터미널 포커스를 참으므로
//   (다른 카드를 눌러 끝낸 경우 · 고치는 중에 온 자동 입양·좌석 종료), 끝난 뒤 아무 칸도 키보드를 갖지 못한 채 남았다.
//   다음 박자에(끝낸 클릭의 기본 동작이 포커스를 옮긴 뒤) **아무도 포커스를 갖지 않았을 때만** 준다 — 주인이 방금 누른
//   입력 칸의 포커스는 빼앗지 않는다(deferPaneFocusUntilModalsClose 와 같은 규칙).
function restorePaneFocusAfterRename(): void {
  setTimeout(() => {
    const a = document.activeElement;
    if ((a == null || a === document.body) && focusedSid != null && !inlineRenameOpen(document)) setFocus(focusedSid);
  }, 0);
}

// ★S1 수정3(오너 2026-11-22 「바꾼 이름이 앱의 다른 곳에서도 그 이름으로 보여야 한다」): 주인이 카드에서 직접 정한 이름
//   (nameByUser)은 그 부서를 보여 주는 다른 화면(관제 센터 「작업」 · 승인 Feed 의 부서 구획)에서도 그 이름이다.
//   부서 레지스트리의 표시명은 바꾸지 않는다(저장 방식 무변경) — 화면이 카드의 이름을 먼저 본다. 주인이 이름을 정하지
//   않은 카드는 종전대로 레지스트리 표시명이다. 소켓으로 카드를 찾는다(부서 탭 하나 = 데몬 하나).
function ownerNamedDept(socket: string | null | undefined, registryName: string): string {
  if (!socket) return registryName;
  const ws = workspaces.find((w) => !w.seat && !w.pending && !w.deleting && w.nameByUser === true && !!w.socket && sameSocket(w.socket, socket));
  return ws && ws.name ? ws.name : registryName;
}

// 06: 그룹 삭제(파괴적) — WKWebView confirm() 무동작이라 2-click 확인 패턴(ws close 차용).
// 멤버 ws 각각에 기존 close 로직(close_surface + 부서면 stop_dept_daemon_by_socket) 재사용 → 부서 teardown 정합 유지.
let groupDeleteArm: number | null = null;
async function confirmDeleteGroup(g: GroupMeta) {
  if (groupDeleteArm !== g.id) {
    groupDeleteArm = g.id;
    setTimeout(() => {
      if (groupDeleteArm === g.id) groupDeleteArm = null;
    }, 2500);
    // 재실행 안내 — 그룹 메뉴를 다시 띄워 '정말 삭제' 항목을 노출.
    const m = document.getElementById("ctx-menu");
    const r = m?.getBoundingClientRect();
    showCtxMenu(r?.left ?? 0, r?.top ?? 0, [
      {
        label: "정말 삭제(워크스페이스 전부 닫기)",
        action: () => confirmDeleteGroup(g),
      },
    ]);
    return;
  }
  groupDeleteArm = null;
  const members = workspaces.filter((w) => w.groupId === g.id && !w.seat); // ★P17: a seat tab is never a group member to delete
  const memberSockets = new Map(members.map((ws) => [ws, ws.socket]));
  // ★I2(2026-09-17 13라운드 · opus 11R minor m1): 탭 닫기와 **동형** — '삭제 중'은 확인 직후에
  //   멤버 전원에 선다. 종전에는 부서마다 stop 직전에야 섰는데, 그보다 앞의 묘비 기록 왕복
  //   (list_depts · T_REG · mac 8s/win 16s)과 `await invoke("close_surface"…)` 루프가 이벤트 루프를
  //   놓는 동안 3초 입양 틱이 잔여 role surface 를 이 탭들에 붙일 수 있다 — 그 sid 는 collectSids
  //   스냅샷에 없어 destroyPaneRuntime 을 못 거치고 탭이 splice 될 때 런타임만 남는다.
  for (const ws of members) ws.deleting = true;
  // ★P17: a member that is the last ordinary tab of its department takes that department's seat tabs with it.
  const memberSeats = new Map(members.map((ws) => [ws, ws.socket && !workspaces.some((o) => !o.seat && !members.includes(o) && o.socket === ws.socket) ? takeSeatTabs(ws.socket) : []]));
  renderWsTabs(); // 표식을 지금 보여 준다(render() 는 pane 을 다시 세우므로 탭만 갱신한다)
  try {
    // ★삭제 의도 선기록(2026-09-16 성찰 1회 F5): 탭별 close 는 teardown **이전 제1행위**로 묘비를
    // 남기는데(그래야 재시작 부활이 차단된다) 이 그룹 삭제 경로만 묘비를 쓰지 않았다. 종전에는
    // 등재 제거(`cys-dept down-sock`)가 무음 실패해도 '저장본에 탭이 없으니' 조용히 안 보였을 뿐인데,
    // 이번 판부터 **레지스트리가 탭의 존재 진실원**이라 그 잔재가 곧 부활이 된다.
    // 실패는 가시화한다(무음 삼킴 금지 — 같은 그룹 재삭제가 재시도다).
    const tombRecordedIds = new Set<number>(); // ★F3: 아래 실패 문구가 사실이 되게 — 부서별 묘비 기록 성공 여부
    // ★G3-b(2026-09-17 10라운드 · codex 5차 ④): 묘비 이름은 **해소된 이름**(등재 키 우선)이다 — 소켓 파서
    //   결과를 기록하면 기록자와 판독기가 다른 식별자를 써서 지운 부서가 되살아난다(탭 닫기 주석 참조).
    //   조회는 **그룹당 1회**다(부서마다 왕복하면 삭제가 N배 느려진다). 조회 실패(null)면 deptLaunchName 이
    //   파서로 폴백하고, 그마저 null 이면 Rust 가 종전대로 소켓에서 파생한다.
    let grpReg: Record<string, { socket?: string }> | null = null;
    try {
      const r = (await rpcT(invoke("list_depts"), T_REG)) as { depts?: Record<string, { socket?: string }> };
      grpReg = r.depts ?? {};
    } catch {
      grpReg = null; // 조회 실패를 빈 레지스트리로 접으면 등재 키 우선 규칙이 '미등재'로 둔갑한다
    }
    for (const ws of members) {
      const socket = memberSockets.get(ws);
      if (!socket) continue;
      try {
        await invoke("dept_tombstone_by_socket", { socket, name: deptLaunchName(socket, grpReg) });
        tombRecordedIds.add(ws.id);
      } catch (e) {
        toast(
          "watchdog",
          "부서 삭제 의도 기록 실패",
          `${e} — 삭제는 계속 진행되나 재시작 시 부활할 수 있습니다. 같은 그룹을 다시 삭제하면 재시도됩니다.`,
        );
      }
    }
    const stopFailed: string[] = []; // ★D1: 종료 실패를 부서마다 토스트하지 않고 그룹 단위로 모아 1회
    for (const ws of members) {
      const socket = memberSockets.get(ws);
      const closeFailures: string[] = [];
      const seatsOfWs = memberSeats.get(ws) ?? [];
      for (const sid of [...collectSids(ws.tree), ...seatsOfWs.flatMap((t) => collectSids(t.tree))]) {
        try {
          await closePane(sid, socket);
        } catch (e) {
          closeFailures.push(`surface:${sid}: ${String(e).slice(0, 200)}`);
        }
      }
      if (closeFailures.length) {
        stopFailed.push(`${ws.name}: ${closeFailures.join(" · ").slice(0, 600)} — ` +
          (tombRecordedIds.has(ws.id) ? "삭제 의도는 기록되어 있습니다." : "삭제 의도 기록은 확인되지 않았습니다."));
        continue; // Continue independent workspaces, never stop this refused one.
      }
      if (workspaces.indexOf(ws) < 0) continue;
      // 부서 데몬 teardown은 '그 socket을 쓰는 마지막 탭'일 때만(close 핸들러와 동일 정합).
      // ★F3: splice 를 종료 뒤로 미뤘으므로 자기 자신(`w !== ws`)을 빼고 센다.
      const stillUsed = !!socket && workspaces.some((w) => w !== ws && !w.seat && w.socket === socket); // ★P17: owner = ordinary tabs only
      // ★F3(2026-09-17 8라운드): 탭 닫기와 같은 계약 — **종료가 확인된 뒤에** 탭을 지운다(낙관적 splice 금지).
      //   실패하면 탭이 남아 다음 기동의 탭 기반 복원 정리가 같은 부서에 down 을 재시도한다(별도 reaper 불요).
      let stopped: DeptStopResult = "not-needed";
      let stopErr = "";
      if (socket && !stillUsed) {
        // ★G4+I2: 진행 표시(buildTab 의 …·aria-busy)와 입양 가드(refreshPaneTitles 의 `!w.deleting`)는
        //   **확인 직후**에 멤버 전원에 서 있다 — 여기서 다시 세우지 않는다(해제는 아래 finally 한 곳뿐).
        try {
          await rpcT(invoke("stop_dept_daemon_by_socket", { socket }), T_STOP);
          stopped = "ok";
        } catch (e) {
          stopped = "failed";
          stopErr = String(e);
        }
      }
      const verdict = deptCloseAfterStop({ stop: stopped, tombRecorded: tombRecordedIds.has(ws.id), error: stopErr });
      if (!verdict.removeTab) {
        ws.tree = null; // pane 은 이미 닫았다 — 죽은 트리를 남기지 않는다(탭은 재시도 손잡이로 유지)
        ws.stopFailed = true; // ★G5: 탭 닫기와 같은 안내('다시 닫아 재시도 / 지금 켜면 삭제 취소')
        stopFailed.push(`${ws.name}: ${verdict.detail}`);
        continue;
      }
      const i = workspaces.indexOf(ws);
      if (i < 0) continue;
      workspaces.splice(i, 1);
      if (i < activeWs) activeWs -= 1; // 활성보다 앞 탭을 닫으면 인덱스가 한 칸 당겨진다
      dropSeatTabs(seatsOfWs);
    }
    if (stopFailed.length) {
      toast(
        "watchdog",
        `부서 삭제 일부 실패 ${stopFailed.length}건`,
        `${stopFailed.join(" · ").slice(0, 600)} 실패한 pane과 부서 탭은 남겨 두었습니다 — 그 탭에서 다시 시도하세요.`,
      );
    }
    await restoreDefaultOwner(); // ★P17 R2: the same owner repair as the tab-close route (empty list -> new selected tab; lost default owner -> repair tab, selection untouched)
    render(); // normalizeGroups가 멤버0이 된 그룹 g를 자동 제거
  } finally {
    // ★I2: 모든 종료 경로(성공·종료 실패로 탭 유지·rpc timeout·예외)에서 해제한다. 지워진 탭에 남는
    //   것은 무해하지만, **남은 탭**에 플래그가 남으면 영구 입양 금지 + 영구 '…' 표식이 된다.
    for (const ws of members) ws.deleting = undefined;
    for (const ts of memberSeats.values()) for (const t of ts) t.deleting = undefined;
    renderWsTabs(); // 남은 탭(종료 실패)의 표식을 실제로 걷는다(위 render() 는 이미 지나갔다)
  }
}

// ws는 번호가 아니라 이름으로 구분 — 이름이 정해지지 않으면 "non title" 표시.
const UNTITLED = "non title";

// 커스텀 컨텍스트 메뉴 (WKWebView 기본 메뉴 대체) — 싱글톤, 바깥 클릭·Esc로 닫힘.
function showCtxMenu(
  x: number,
  y: number,
  items: { label: string; action: () => void; disabled?: boolean }[],
) {
  document.getElementById("ctx-menu")?.remove();
  const menu = document.createElement("div");
  menu.id = "ctx-menu";
  const closeMenu = () => {
    menu.remove();
    window.removeEventListener("mousedown", dismiss, true);
    window.removeEventListener("keydown", onKey, true);
  };
  const dismiss = (e?: Event) => {
    if (e instanceof MouseEvent && menu.contains(e.target as globalThis.Node)) return;
    closeMenu();
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") dismiss();
  };
  for (const it of items) {
    const row = document.createElement("div");
    // disabled = 표시 전용 행(경로 표시 등) — 클릭 무반응(CSS pointer-events 차단과 짝)
    row.className = "ctx-item" + (it.disabled ? " disabled" : "");
    row.textContent = it.label;
    if (!it.disabled)
      row.addEventListener("mousedown", (e) => {
        e.preventDefault();
        closeMenu();
        it.action();
      });
    menu.appendChild(row);
  }
  menu.style.left = `${x}px`;
  menu.style.top = `${y}px`;
  document.body.appendChild(menu);
  // 화면 밖으로 나가면 안쪽으로 보정
  const r = menu.getBoundingClientRect();
  if (r.right > window.innerWidth) menu.style.left = `${window.innerWidth - r.width - 4}px`;
  if (r.bottom > window.innerHeight) menu.style.top = `${window.innerHeight - r.height - 4}px`;
  window.addEventListener("mousedown", dismiss, true);
  window.addEventListener("keydown", onKey, true);
}

// 배경 테마 팝오버 — 컬러피커 + 기본값 복원. showCtxMenu의 바깥클릭·Esc 닫기 패턴 재사용.
// 컬러피커 input 이벤트마다 applyBgColor 라이브 적용(localStorage 영속은 applyBgColor 내부).
function openThemePopover(anchor: HTMLElement) {
  document.getElementById("theme-pop")?.remove();
  const pop = document.createElement("div");
  pop.id = "theme-pop";
  const close = () => {
    pop.remove();
    window.removeEventListener("mousedown", dismiss, true);
    window.removeEventListener("keydown", onKey, true);
  };
  const dismiss = (e?: Event) => {
    if (e instanceof MouseEvent && pop.contains(e.target as globalThis.Node)) return;
    close();
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") close();
  };

  const row = document.createElement("label");
  row.className = "theme-pop-row";
  row.textContent = "배경색";
  const picker = document.createElement("input");
  picker.type = "color";
  picker.value = currentBg();
  picker.addEventListener("input", () => applyBgColor(picker.value));
  row.appendChild(picker);

  // 폰트 선택(오너 요청 2026-07-12) — 선택지=appearance.ts FONT_CHOICES, 변경 즉시 전 pane 적용.
  const fontRow = document.createElement("label");
  fontRow.className = "theme-pop-row";
  fontRow.textContent = "폰트";
  const fontSel = document.createElement("select");
  for (const c of FONT_CHOICES) {
    const o = document.createElement("option");
    o.value = c.face ?? "";
    o.textContent = c.label;
    fontSel.appendChild(o);
  }
  fontSel.value = FONT_CHOICES.some((c) => c.face === fontFace) ? (fontFace ?? "") : "";
  fontSel.addEventListener("change", () => applyFontFace(fontSel.value || null));
  fontRow.appendChild(fontSel);

  const reset = document.createElement("button");
  reset.className = "theme-pop-reset";
  reset.textContent = "기본값 복원";
  reset.addEventListener("click", () => {
    applyBgColor(null);
    picker.value = DEFAULT_BG;
    applyFontFace(null);
    fontSel.value = "";
  });

  pop.append(row, fontRow, reset);

  // 앵커(테마 버튼) 하단에 배치 후 화면 밖으로 나가면 안쪽으로 보정.
  const r = anchor.getBoundingClientRect();
  pop.style.left = `${r.left}px`;
  pop.style.top = `${r.bottom + 4}px`;
  document.body.appendChild(pop);
  const pr = pop.getBoundingClientRect();
  if (pr.right > window.innerWidth) pop.style.left = `${window.innerWidth - pr.width - 4}px`;

  window.addEventListener("mousedown", dismiss, true);
  window.addEventListener("keydown", onKey, true);
}

/// ⚠ 내부 복구 경로(마지막 탭 닫힘·purge 후 빈 목록)도 이 함수를 부른다 — 여기서 던지거나
/// 막으면 그 복구가 깨진다. 리셋 가드는 **사용자 진입점**(btn-ws-new·팔레트)에만 배선한다(P1-3).
async function addWorkspace(select = true): Promise<Workspace> {
  const sid = await newSurface();
  const ws: Workspace = { id: wsCounter++, name: UNTITLED, tree: { type: "pane", sid } };
  workspaces.push(ws);
  if (!select) {
    // ★P17 R2: a repair tab - the owner stays on the tab he is on, in selection and focus; only the tab bar and the saved layout learn of it
    renderWsTabs();
    saveLayout();
    return ws;
  }
  activeWs = workspaces.length - 1;
  render();
  setFocus(sid);
  return ws;
}

// 부서 socket 경로에서 원래 부서명 역산 — unix(~/.local/state/cys-dept-<name>/cys.sock)와
// ★Windows named pipe(\\.\pipe\cys-dept-<name> — RC-4 규약·dept_socket_path 정합) 양쪽 지원(2026-07-10).
// rename으로 ws.name이 바뀌어도 socket은 불변이므로, 재-launch가 '다른 소켓 새 데몬'을 만들어
// 원래 데몬을 고아화하는 것을 막는다(시나리오4). Windows 분기 이전엔 null→ws.name 폴백으로 이 가드가
// Windows에서 무동작(rename 후 재-launch가 고아 유발)이었다 — 분기 추가로 가드가 비로소 작동한다.
// deptNameFromSocket 는 deptlabel.ts 로 이관됐다(유닛 테스트가 제품 함수를 직접 부르게 하려고).

// 멀티마스터 F4: 새 '부서 workspace' 런칭 = 새 부서 데몬 spawn(cys-dept launch 단일 진입점).
// 첫 부서가 생기면 백엔드(cys-dept)가 기본 데몬을 CEO로 자동 승격한다.
// ① 표시 지연(안 C): 무거운 launch await(실측 이 맥 25~30초 · 느린 PC 는 1분 넘게 · 윈도우 11 러너 약 43~44초 — 대기 문구가 말하는 값) '전에' placeholder 탭을 즉시 render — 체감 지연 0.
// ② 고아 방지(안 A): 빈 newSurface를 만들지 않는다. cys-dept가 띄우는 role=master surface가
//    refreshPaneTitles 자동입양으로 '첫 pane'이 되게 한다(빈 셸 미생성 → 고아 0).
// ★U16(0.14.41): teamSpec = 오너가 팀 제안 확인 창에서 [만들기]를 누른 팀(이름·하는 일). 새 생성 경로가
//   아니라 같은 allocate_dept_daemon 에 인자 하나를 더한다(Tauri 가 feed 대조·검증 후 cys-dept allocate
//   --team-spec-b64). 호출처는 runTeamProposalFlow 하나(teamproposal.test.ts 배선 핀).
// ★REVIEW1 m5: 반환이 `null` 이면 "placeholder 탭이 생성 도중 닫혀 새 데몬을 회수했다"는 뜻
// (아래 "탭 ×로 닫혔으면" 분기) — 팀이 안 만들어진 게 아니라 오너가 스스로 취소한 경우지만,
// 호출측(runTeamProposalFlow)이 이 경우까지 성공("✅ 팀을 만들었습니다")으로 알리고 feed_reply
// allow 를 보내면 사실과 다른 카드 소각이 된다.
async function addDeptWorkspace(catalogKey?: string, teamSpec?: TeamSpec): Promise<Workspace | null> {
  // ★A4(성찰 확정): 이 경로는 **새 부서 cysd 를 spawn** 한다(allocate_dept_daemon→cys-dept launch) —
  // 리셋 진행/완료 중이면 격리 게이트를 Err 로 만들어 리셋을 반토막 내거나, 격리로 옮겨지는
  // ~/.cys·state 밑에 레지스트리를 재생성한다. 그래서 **모든 호출부가 daemonActionBlocked()로
  // 먼저 막는다**(여기서 throw 하지 않는 이유: 팔레트 경로가 미처리 rejection이 된다).
  // 신규 호출부를 추가하면 그 진입점에도 같은 가드를 반드시 배선하라.
  // 클릭 즉시 placeholder 탭(tree:null·socket 미정) push+render — launch await 동안 시각 피드백 제공.
  // 번호는 백엔드 allocate(레지스트리 flock RMW)가 확정하므로 placeholder name은 미정("…")으로 두고
  // 반환 info.name으로 확정한다(UI 번호 계산 폐기 → lowest-unused 재사용·멀티창 충돌0).
  // ★0.14.43(GU): pendingSince = 대기 문구의 경과 시작 · progressId = 이 호출의 진행 id(Tauri 가 cys-dept 의 단계 표지를 이 id 로 올린다 · 호출마다 다르다).
  const ws: Workspace = { id: wsCounter++, name: "…", tree: null, pending: true, pendingSince: Date.now() };
  const progressId = deptProgressId(ws.id);
  workspaces.push(ws);
  activeWs = workspaces.length - 1;
  render();
  try {
    const info = (await invoke("allocate_dept_daemon", { catalogKey, teamSpec, progressId })) as {
      socket: string;
      socket_slug?: string;
      name: string;
      display_name?: string;
      spawned?: boolean; // ★R2F-UI(A3 n1): 백엔드가 `spawn` 단계 표지를 읽었는지(가산 키 — 표지를 한 번도 못 읽었거나 구 백엔드면 없다)
    };
    ws.name = info.display_name ?? info.name; // ★표시명(create 카탈로그·U16 팀 제안) 또는 부서 번호(레거시)
    if (info.socket_slug && info.socket) socketForSlug.set(info.socket_slug, info.socket);
    // 멱등 합류 — 같은 부서 socket의 (이 placeholder가 아닌) 탭이 이미 있으면(연타·재호출이 같은 데몬을
    // 멱등 반환) placeholder를 폐기하고 기존 탭을 활성화한다. w !== ws 가드로 자기 자신과 오매칭 방지.
    const dup = workspaces.find((w) => w !== ws && w.socket && w.socket === info.socket);
    // placeholder가 launch await 중 탭 ×로 닫혔으면: 같은 소켓을 쓰는 다른 탭(dup)이 없을 때
    // 방금 spawn된 부서 데몬을 회수해 무탭 headless 누수를 막는다(close 핸들러는 socket 미정이라 미회수).
    if (workspaces.indexOf(ws) < 0) {
      // ★D1: 실패를 의도적으로 무시한다 — 생성 도중 사용자가 닫은 placeholder 의 보조 회수라 알릴 '탭'이 없고, 회수에
      //   실패한 데몬은 등재된 채 살아 있으므로 다음 시작의 레지스트리 대조(missingKnownWorkspaces)가 탭으로 되살려
      //   보이게 한다(조용히 사라지는 경로가 아니다).
      if (!dup && info.socket) await invoke("stop_dept_daemon_by_socket", { socket: info.socket }).catch(() => {});
      // ★REVIEW1 m5: dup(다른 탭이 같은 소켓을 이미 물고 있음)이면 그 탭을 진짜 결과로 돌려주고,
      // 아니면(방금 만든 데몬을 여기서 회수했다) null 로 "회수됨"을 알린다 — 종전에는 지워진
      // placeholder(ws)를 그대로 돌려줘 호출측이 성공과 구분할 수 없었다.
      return dup ?? null;
    }
    if (dup) {
      const pi = workspaces.indexOf(ws);
      if (pi >= 0) workspaces.splice(pi, 1); // indexOf -1 시 splice(-1,1)이 엉뚱한 ws 제거하는 것 방지
      activeWs = Math.max(0, workspaces.indexOf(dup));
      render();
      const firstSid = collectSids(dup.tree)[0];
      if (firstSid != null) setFocus(firstSid);
      return dup;
    }
    // 안 A(C4 더블 surface 해소): cys-dept(create·allocate 모두 role=master '빈 셸' — WP-11 일원화)가 부서장
    // role=master surface를 띄우므로 UI는 plain 셸을 직접 만들지 않는다. socket 확정 + pending 해제 → refreshPaneTitles
    // 자동입양이 그 master(빈 셸)를 '첫 pane'으로 채운다(rolePri master=0 → 좌측·focus). 별도 UI 셸 0·더블 surface 0.
    // 탭이 await 중 닫혀도(close 핸들러가 socket 기준 데몬 teardown) 좀비 없음 — 별도 plain-셸 회수 불필요.
    ws.socket = info.socket;
    ws.pending = false;
    // ★0.14.43(GU): 이 세션에서 **새로 만든** 팀 표지(표시 전용) — 성공 분기에서만 세운다(멱등 합류·취소·실패 분기에는 세우지 않는다). render() 보다 먼저 서야
    //   빈 탭이 '아직 켜지 않았습니다'(방금 만든 팀에는 거짓)를 잠깐 비추지 않는다. 첫 안내는 성공 직후 한 번 — 표시 실패가 생성 성공을 뒤집지 않게 가둔다.
    // ★R1F-UB(S4 m4): 그리고 **이 호출이 데몬을 띄웠을 때만** 세운다 — 팩이 `spawn` 단계 표지를 냈다. 기존 팀을 돌려받은 호출(create 의 REUSE_UP·REUSE_BOOTING ·
    //   allocate 의 멱등 반환 · 이미 가동 중인 데몬 재사용)은 spawn 표지가 없다(다른 표지는 온다) → 표지·첫 안내 없음(문서: '새로 만든 팀에만').
    // ★R2F-UI(A3 n1): 그 판정은 **명령 응답의 `spawned`** 가 1순위다 — 백엔드가 표지를 읽는 즉시 기억해 응답 객체에 싣는다(이벤트와 응답이 다른 통로로 와서 도착 순서가 보장되지 않는다 —
    //   종전 식은 응답이 도착한 순간의 pendingSpawned·pendingStage 를 봐, `done` 표지만 늦게 도착하면 기존 팀이 새 팀으로 읽힐 수 있었다). 응답에 그 키가 없으면(구 백엔드 · 표지를 한 번도 못 읽음)
    //   종전 식 그대로다: 이벤트로 `spawn` 을 받았거나(pendingSpawned) 표지를 한 번도 못 받았으면(pendingStage 없음 = 진행 표지를 내지 않는 구 팩 · 스트리밍 끔 · 이벤트 유실) **현행 유지** — 새 팀으로 보고 안내를 낸다.
    const spawned = typeof info.spawned === "boolean" ? info.spawned : ws.pendingSpawned === true || ws.pendingStage === undefined;
    if (spawned) ws.createdAt = Date.now();
    render();
    if (spawned) {
      try {
        showDeptFormation(ws, "booting");
      } catch {
        /* 안내 실패는 무음 — 생성은 이미 끝났다(아래 catch 의 롤백으로 새면 성공한 팀을 지운다) */
      }
    }
    await refreshPaneTitles(); // 방금 띄운 master surface를 즉시 입양(3초 인터벌 대기 없이). 부팅 실패 시
    //                            tree:null로 남고 master 등장 시 인터벌이 재입양(start()의 비활성 부서 처리와 정합).
    return ws;
  } catch (e) {
    // 실패 시 placeholder 롤백 — 유령 탭이 남지 않게 제거.
    const i = workspaces.indexOf(ws);
    if (i >= 0) workspaces.splice(i, 1);
    if (activeWs >= workspaces.length) activeWs = Math.max(0, workspaces.length - 1);
    // newSurface가 데몬 spawn 후 실패하면 등록된 부서 데몬이 무탭 고아로 남는다 — socket 확정됐으면 회수.
    // ★D1: 회수 실패는 의도적으로 무시한다 — 바로 아래 `throw e` 가 생성 실패를 호출측(launchDept) 토스트로 이미 알리고,
    //   회수 실패로 남은 등재 데몬은 다음 시작의 레지스트리 대조(missingKnownWorkspaces)가 탭으로 되살려 보이게 한다.
    if (ws.socket) await invoke("stop_dept_daemon_by_socket", { socket: ws.socket }).catch(() => {});
    render();
    throw e;
  }
}

// ★0.14.43(GU) 「팀 직접 만들기」 단계 표지 · 팀원 부팅 안내 — 배선(문구·판정은 deptprogress.ts 의 순수 함수 · 이 안내는 **표시 전용**이라 어떤 명령도 보내지 않는다).

/// 'dept-create-progress' 이벤트(Tauri 가 올린 팩의 `@stage` 표지): 진행 id 가 맞는 **대기 중** 탭의 단계만 고친다. payload 는 신뢰하지 않는다(parseDeptProgressPayload).
/// 그 탭이 지금 보이면 문구 노드만 고친다(전체 render() 를 다시 부르면 스피너가 다시 만들어진다) — 안 보이면 값만 적어 두고 다시 그릴 때 보인다.
function onDeptCreateProgress(payload: unknown): void {
  const p = parseDeptProgressPayload(payload);
  if (!p) return;
  for (const ws of workspaces) {
    if (!ws.pending || deptProgressId(ws.id) !== p.id) continue;
    ws.pendingStage = p.stage;
    if (p.stage === "spawn") ws.pendingSpawned = true; // ★R1F-UB(S4 m4): 이 호출이 데몬을 띄웠다 — 응답에 `spawned` 가 없을 때(구 백엔드)만 성공 분기가 '새로 만든 팀' 표지를 세울지 이것으로 가른다(R2F-UI)
    const paint = deptPendingPainters.get(ws.id);
    if (paint) paint();
  }
}

/// ★R2F-UI(A3 M1 (b)·n13) 팀원 부팅 안내의 '그 팀 좌석 목록을 마지막으로 받은 때' 기록 — Workspace 필드가 아니라 WeakMap 이다: 런타임 전용 표시 상태라 saveLayout 직렬화에 새지 않고(저장되면 다음 기동이
/// 옛 안내를 되살린다) 탭 객체가 사라지면 함께 사라진다. listAt = 마지막으로 목록(배열)을 받은 시각(ms · 아직 못 받았으면 팀을 만든 시각) · seated = 그때 붙은 의무 역할 수(안내 문구의 자리 수) ·
/// silentShown = 「팀 데몬이 응답하지 않습니다」 를 이미 알렸다(상한에서 한 번뿐).
/// ★후속(정체 판정): grewAt = 붙은 의무 역할 수가 **마지막으로 늘어난** 때(ms · 처음 목록을 받은 틱이 기준 · 늘 때마다 갱신 · 줄어드는 것은 갱신하지 않는다 · 목록을 한 번도 못 받았으면 없음) ·
/// stallShown = 「자리가 더 붙지 않습니다」 를 이미 알렸다(한 번뿐 — 알린 뒤에는 켜는 중 갱신을 멈추고 15분 상한의 「15분 경과」 도 내지 않는다). 표시 전용 — 어떤 명령도 보내지 않는다.
const formationTrack = new WeakMap<Workspace, { listAt: number; seated: number; grewAt?: number; silentShown?: boolean; stallShown?: boolean }>();

/// 팀원 부팅 안내(sticky 토스트 · id `dept-formation:<소켓>`)를 한 번 낸다 — 같은 id 는 갱신이다. 낸 상태·열쇠를 탭에 적어 두어
/// 다음 틱(checkDeptFormationNotices)이 '값이 바뀔 때만' 다시 내게 한다. 매 호출이 알람 이력을 돌리므로 초 단위로 부르지 않는다.
/// state = booting(켜는 중 · 주기 갱신) · seated(의무 역할 다섯이 모두 붙음 — 한 번) · check(15분 상한까지 다 안 붙음 — 일반 알림 · 한 번) · silent(15분 상한인데 좌석 목록을 못 받음 — 경고 · 한 번) ·
/// stall(자리가 3분 동안 더 붙지 않음 — 일반 알림 · 한 번).
/// ★R2F-UI(A3 n13): 모든 문구의 자리 수는 **붙은 의무 역할 수**다 — 인자 seated(판정이 센 값)가 있으면 그것, 없으면 그 팀 소켓의 목록을 마지막으로 받았을 때의 값(formationTrack · 아직 못 받았으면 0).
///   종전 booting 의 '지금 N자리' 는 탭의 칸 수(collectSids — 사용자가 연 셸 포함)라 같은 팀의 다른 문구('아직 N자리')와 N 이 달랐다. 알림 등급은 deptFormationNoticeKind 가 정한다.
function showDeptFormation(ws: Workspace, state: DeptFormationState, seated?: number): void {
  if (!ws.socket || ws.createdAt === undefined) return;
  const elapsedSec = Math.floor((Date.now() - ws.createdAt) / 1000);
  const seats = seated !== undefined ? seated : (formationTrack.get(ws)?.seated ?? 0);
  const t = deptFormationText({ seats, elapsedSec, state });
  stickyToast(deptFormationToastId(ws.socket), deptFormationNoticeKind(state), t.title, t.body);
  ws.formationView = { state, key: deptFormationNoticeKey({ seats, elapsedSec, state }) };
}

/// 기존 3초 주기 refreshPaneTitles 끝에서 부르는 가벼운 점검(새 타이머 0): ① 닫힌 탭의 안내를 거둔다(탭이 어떤 경로로 사라졌든 — 탭 ×·그룹 삭제·롤백)
/// ② ★완료 판정(R1F-UB · S4 B1) — 이 세션에서 새로 만든 탭의 **소켓의 좌석 목록**(이번 틱이 받은 list_surfaces 의 역할 · seatRoles)에서 의무 역할 다섯이 모두 붙었으면
///    「팀 자리가 모두 붙었습니다」로 **한 번** 바꾸고 더 갱신하지 않는다(formationDone — 토스트는 수명대로 사라진다 · '준비 완료'라고 단정하지 않는다: 에이전트가 떴는지는 화면이 모른다).
///    15분(DEPT_FORMATION_CAP_SECS)에 닿았는데 다 안 붙었으면 「팀원 켜기 — 15분 경과」(**일반 알림** — 설치하지 않은 프로그램의 자리는 생기지 않는 것이 정상일 수 있다)를 **한 번** 알리고 접는다.
///    그 소켓의 목록을 못 받은 틱(시간 초과 등)은 판정을 건너뛴다.
///    편성 결과 feed 는 보지 않는다 — 편성 도구는 본부 데몬으로 feed 를 내고 화면의 socketForSlug 에는 부서 소켓만 있어 부서 탭과 대응시킬 수 없었다(종전 배선은 닿지 않았다).
/// ③ ★R2F-UI(A3 M1 (b)) 목록을 **연속으로 60초 넘게** 못 받은 팀은 「켜는 중」 갱신을 멈춘다(토스트는 수명으로 사라지고, 목록이 다시 오면 이어 간다). 15분 상한에 닿았는데 최근 60초 안에 받은 목록이 없으면
///    「팀 데몬이 응답하지 않습니다 — 확인 필요」(경고)를 **한 번** 알린다(그 팀이 켜졌는지 화면이 모르는 채로 입을 다물지 않는다 — 가장 '확인 필요'가 필요한 경우). 목록이 나중에 다시 오면 그때 위 ②의 판정이 난다.
///    삭제 중(deleting)·종료 실패(stopFailed) 탭은 켜지는 중인 팀이 아니라 점검하지 않는다(종료 실패로 남은 탭에 '켜는 중' 이 계속 뜨던 것).
/// ④ 그 밖에는 안내를 **열쇠가 바뀔 때만** 다시 낸다(붙은 자리 수 · 경과 '분' · 45초 수명 칸) — 토스트가 수명(60초)으로 사라졌으면(점검이 밀려 갱신 칸을 놓쳤다) 다시 낸다(S4 m3)
/// ⑤ 사용자가 안내를 **× 버튼으로** 닫았으면(formationView.muted · noteToastClosedByUser 만 세운다) 주기 갱신을 멈춘다(닫힌 안내를 되살리는 재점등 스팸 금지 — ②의 최종 안내는 그래도 한 번 낸다).
/// ⑥ ★후속(정체 판정 · A2 B-1 최소 수정안 2) 부서장 자리는 붙어 있는데(붙은 의무 역할 수 ≥ 1) 다섯이 안 됐고 15분 상한 전이며 **이번 틱에 그 팀의 목록을 받았고** 붙은 수가 마지막으로 늘어난 때부터 180초 이상이면
///    「팀원 켜기 — 자리가 더 붙지 않습니다」(일반 알림)를 **한 번** 알린다(claude 만 깐 PC 는 3자리에서 더 늘지 않는다). 기준 시각(grewAt)은 처음 목록을 받은 틱에서 서고 수가 늘 때마다 밀린다(줄어드는 것은 밀지 않는다).
///    알린 뒤: 「켜는 중」 주기 갱신을 멈춘다 · 판정은 계속 본다 — 상한 전에 다섯이 모두 붙으면 「팀 자리가 모두 붙었습니다」 를 한 번 내고 끝 · 15분 상한에 닿으면 **추가 알림 없이** 끝낸다(이미 사실을 알렸다 — 「15분 경과」 를 또 내지 않는다) ·
///    목록 무응답(③)은 종전대로 독립이다. 이 알림은 ②의 최종 안내와 같은 계열이라 **× 로 닫았어도 한 번 난다**(muted 를 보지 않는다).
function checkDeptFormationNotices(seatRoles?: ReadonlyMap<string, string[] | null>): void {
  const live = new Set<string>();
  for (const w of workspaces) if (w.socket) live.add(deptFormationToastId(w.socket));
  for (const id of [...stickyToasts.keys()]) {
    if (id.startsWith(DEPT_FORMATION_TOAST_PREFIX) && !live.has(id)) dismissToast(id);
  }
  const now = Date.now();
  for (const ws of workspaces) {
    if (ws.pending || !ws.socket || ws.createdAt === undefined || ws.formationDone || ws.deleting || ws.stopFailed) continue;
    const elapsedSec = Math.floor((now - ws.createdAt) / 1000);
    const v = deptFormationVerdict(seatRoles === undefined ? undefined : seatRoles.get(ws.socket), elapsedSec);
    let track = formationTrack.get(ws);
    if (track === undefined) {
      track = { listAt: ws.createdAt, seated: 0 };
      formationTrack.set(ws, track);
    }
    if (v.verdict !== "skip") {
      // 이번 틱에 그 소켓의 좌석 목록(배열)을 받았다 — 수신 시각과 그때 붙은 의무 역할 수를 적는다(skip = 못 받음 · 배열이 아님 → 적지 않는다).
      // ★후속(정체 판정): 붙은 수가 **늘어난** 틱(또는 처음 목록을 받은 틱 = 기준)에서만 grewAt 을 민다 — 같거나 줄어든 틱은 밀지 않는다(직전 관측과 비교 — 되돌아온 자리의 증가도 늘어난 때로 센다).
      if (track.grewAt === undefined || v.seated > track.seated) track.grewAt = now;
      track.listAt = now;
      track.seated = v.seated;
    }
    if (v.verdict === "seated" || v.verdict === "check") {
      // 다섯이 모두 붙은 것(seated)은 정체 알림 뒤에도 한 번 내고 끝낸다. 15분 상한(check)에 닿았을 때 이미 정체를 알렸으면 **추가 알림 없이** 끝낸다(「15분 경과」 를 또 내지 않는다).
      if (v.verdict === "seated" || !track.stallShown) showDeptFormation(ws, v.verdict, v.seated);
      ws.formationDone = true;
      continue;
    }
    // ★후속(정체 판정): 이번 틱에 목록을 받았고(wait = 목록 있음 ∧ 다섯 미만 ∧ 상한 전) 부서장 자리가 붙어 있으며 붙은 수가 180초 이상 늘지 않았으면 — 한 번 알린다(× 로 닫았어도 난다 · muted 를 보지 않는다).
    if (v.verdict === "wait" && !track.stallShown && deptFormationStalled(v.seated, track.grewAt, now)) {
      track.stallShown = true;
      showDeptFormation(ws, "stall", v.seated);
      continue;
    }
    const silent = deptFormationListSilent(track.listAt, now);
    // 상한에 닿았는데 이번 틱에 그 소켓의 목록을 못 받았다 — 최근 60초 안에 받은 목록도 없으면 「팀 데몬이 응답하지 않습니다」 를 한 번 알린다(접지는 않는다: 목록이 다시 오면 다음 틱에 판정한다 ·
    // 이미 알렸으면 갱신 없이 넘어간다 — 무한 갱신 금지). 최근 60초 안에 받은 목록이 있으면(방금 한 틱 못 받았을 뿐) 말하지 않고 다음 틱에 다시 본다.
    if (deptFormationCapped(elapsedSec)) {
      if (silent && !track.silentShown) {
        track.silentShown = true;
        showDeptFormation(ws, "silent");
      }
      continue;
    }
    if (silent) continue; // 목록을 60초 넘게 못 받았다 — 「켜는 중」 갱신을 멈춘다(마지막 안내는 수명으로 사라지고, 목록이 다시 오면 아래에서 이어 간다)
    if (track.stallShown) continue; // 정체를 알렸다 — 「켜는 중」 주기 갱신을 멈춘다(수명으로 사라져도 다시 내지 않는다 · 판정은 위에서 계속 본다)
    const view = ws.formationView;
    if (!view) {
      showDeptFormation(ws, "booting"); // 첫 안내가 아직 안 나갔다(성공 직후 한 번이 빠졌을 때의 안전망)
      continue;
    }
    if (!stickyToasts.has(deptFormationToastId(ws.socket))) {
      if (view.muted) continue; // 사용자가 × 로 닫았다 — 되살리지 않는다
      showDeptFormation(ws, "booting"); // 수명 만료로 사라졌다(닫은 것이 아니다) — 다시 낸다
      continue;
    }
    if (deptFormationNoticeKey({ seats: track.seated, elapsedSec, state: view.state }) === view.key) continue;
    showDeptFormation(ws, "booting");
  }
}

/// 사용자가 토스트의 × 버튼을 눌렀다(addToastCloseButton 의 click 처리기 — **이 경로에서만** 부른다) — 팀원 부팅 안내(`dept-formation:<소켓>`)면 그 팀의 닫음 표식(formationView.muted)을 세운다.
/// 수명 만료(stickyToast 의 타이머)·탭 닫힘 정리(checkDeptFormationNotices)·같은 id 의 갱신은 이 경로가 아니라 표식이 서지 않는다 — 점검이 '토스트 없음 ∧ 표식 없음'이면 다시 낸다(S4 m3).
/// 안내가 없는 탭·다른 id(접두가 같아도 소켓이 다른 것 포함)·이상한 입력은 무동작이다 — 대조는 안내 id 의 정본(deptFormationToastId) 일치 하나다.
function noteToastClosedByUser(id: string): void {
  for (const ws of workspaces) {
    if (ws.socket && deptFormationToastId(ws.socket) === id && ws.formationView) ws.formationView.muted = true;
  }
}

// ★U16(0.14.41) 말로 팀 만들기 — 팀 제안 카드의 [확인 창 열기] 흐름(함수 경계 = 통합 교체 지점).
// 순서 계약(teamproposal.test.ts 배선 핀): 재진입 가드(첫 await 앞) → 판독·확인 창(confirmModal) →
//   기존 생성 경로(addDeptWorkspace — 새 생성 경로 0) → **생성 성공 뒤에만** feed_reply allow.
//   [나중에]·창 바깥 = 아무것도 하지 않는다(제안 pending 유지 · 거부 아님 — 반박 M6).
//   생성 실패 = 응답하지 않는다(카드 유지 · 다시 시도 가능 — cys-dept 가 같은 제안 id 를 멱등 처리해
//   팀이 둘 생기지 않는다). 자동 팝업은 없다 — 이 함수의 호출처는 카드 버튼 하나다.
// ★통합(WP-A2 U17): 재진입 가드·진행 중 버튼 잠금을 openTeamCreateFlow/confirmAndCreateTeam 과
//   같은 모듈 변수(teamFlowBusy·deptBtnEl)로 공유한다 — 「팀 직접 만들기」 확인 창과 이 카드의 확인
//   창이 동시에 뜨는 경합을 가드 하나로 원천 차단(가드 공유 = 확인 창 중복 원천 차단). 확인 창 내용
//   (buildTeamConfirm)은 제안 고유 정보(이름·하는 일·발행자)라 buildDeptCreatePlan 과 합치지 않는다 —
//   바깥 계약(순서·응답 시점·나중에의 뜻)은 그대로다.
async function runTeamProposalFlow(item: FeedItem): Promise<void> {
  if (teamFlowBusy) {
    notifyTeamFlowBusy(); // 재진입 차단 — 첫 await 앞(확인 창 겹침·중복 생성 방지, WP-A2 공유 가드)
    return;
  }
  teamFlowBusy = true;
  let lockedDeptBtn = false;
  try {
    if (!started) {
      toast("watchdog", "화면 복원 중입니다", "복원이 끝난 뒤 카드에서 다시 여세요(제안은 그대로 남아 있습니다).");
      return;
    }
    if (daemonActionBlocked()) return;
    const parsed = parseTeamProposal(item);
    if (!parsed.ok) {
      toast("health", "팀 제안을 열 수 없습니다", parsed.reason);
      return;
    }
    let firstTeam: boolean | null = null;
    try {
      const reg = (await invoke("list_depts")) as { depts?: Record<string, unknown> };
      firstTeam = Object.keys(reg.depts ?? {}).length === 0;
    } catch {
      firstTeam = null; // 명부 판독 실패 — 확인 창 문구를 조건형으로
    }
    const c = buildTeamConfirm(parsed.spec, { firstTeam });
    const ok = await confirmModal(c.title, c.body, c.yesLabel, c.noLabel);
    // ★(2026-09-23 §5-4) 이 함수에서 토스트 없이 끝나는 경로는 아래 한 줄뿐이고 **의도된** 것이다 — 사용자가 확인
    //   창을 [나중에]·바깥 클릭으로 스스로 닫았다(창이 사라지는 것이 가시 효과 · 제안은 pending 그대로). 그 밖의
    //   종료는 전부 토스트·busy 안내 뒤다(daemonActionBlocked 도 스스로 토스트를 낸다 — confirmlayer.test.ts 가 못박는다).
    if (!ok) return; // 의도된 무음: 나중에 — 제안은 그대로 남는다(거부 아님)
    if (daemonActionBlocked()) return; // 확인 창 대기 중 상태 변화 재검사
    // ★통합: teamFlowBusy 가 확인 창부터 생성 완료까지를 통으로 잠그므로(공유 가드), 여기서 별도로
    //   "다른 팀 만들기가 진행 중" 을 재확인할 필요가 없다(그 경합은 함수 첫 줄에서 이미 막힌다).
    const btn = deptBtnEl();
    if (btn) {
      btn.disabled = true; // ＋부서 경로 버튼 표시 겸용(가드 본체는 공유 teamFlowBusy)
      lockedDeptBtn = true;
    }
    let created: Workspace | null;
    // ★성찰 A(minor): 생성 구간(addDeptWorkspace await)에도 deptLaunchInFlight 를 세운다 —
    //   notifyTeamFlowBusy() 가 이 표지로 "생성 중"과 "확인 창 대기"를 구분한다(teamFlowBusy 만으로는
    //   둘 다 true 라 구분이 안 된다). 세우지 않으면 이 구간에 ⌘K 「팀 직접 만들기」를 눌렀을 때
    //   실제로는 생성 중인데 "열려 있는 창을 먼저 마치거나 닫아 주세요"라고 잘못 안내한다.
    deptLaunchInFlight = true;
    try {
      created = await addDeptWorkspace(undefined, parsed.spec);
    } catch (e) {
      toast("health", "팀 만들기 실패 — 제안은 그대로 남아 있습니다", teamCreateErrorText(e));
      return;
    } finally {
      deptLaunchInFlight = false;
    }
    if (!created) {
      // ★REVIEW1 m5: 생성 도중 placeholder 탭을 닫아 새 데몬을 회수한 경우 — allow 를 보내지
      // 않는다(카드는 pending 유지). 다시 열면 addDeptWorkspace 의 멱등 경로가 같은 팀을 돌려준다.
      toast("health", "팀 만들기 취소됨", "생성 중 탭을 닫아 되돌렸습니다 — 제안은 그대로 남아 있습니다(카드에서 다시 여세요).");
      return;
    }
    try {
      await invoke("feed_reply", { requestId: item.request_id, decision: "allow" });
      toast("watchdog", "✅ 팀을 만들었습니다", `'${parsed.spec.display}' — 팀장 자리가 먼저 뜨고 팀원 자리는 이어서 채워집니다.`);
    } catch (e) {
      // 팀은 만들어졌다 — 제안 정리만 실패(카드 잔존). 다시 [만들기]를 눌러도 같은 팀을 돌려준다(멱등).
      toast("health", "팀은 만들었으나 제안 정리 실패", feedReplyErrorText(e));
    }
  } finally {
    if (lockedDeptBtn) {
      const btn = deptBtnEl();
      if (btn) btn.disabled = false;
    }
    teamFlowBusy = false;
    refreshFeed();
    refreshSidebarStatus();
  }
}

// ---------- actions ----------

// timeoutMs 를 주면 **create_surface RPC 에만** 상한을 건다(makePane 부작용은 경주 밖).
// rpcT 로 이 함수 전체를 감싸면 안 되는 이유는 rpcT 머리말 참조 — 고아 pane 런타임이 되살아난다.
// ⚠상한이 이겨도 데몬이 뒤늦게 surface 를 만들었을 수는 있다(역할 없는 셸 1개 — 화면엔 안 붙고
// 다음 기동에서 정리된다). 그 잔여보다 '복원 체인 영구 정지'가 훨씬 비싸므로 상한을 택한다.
async function newSurface(cwd: string | null = null, socket?: string, timeoutMs?: number): Promise<number> {
  const call = invoke("create_surface", { socket, cwd, title: null, rows: 35, cols: 120 });
  const r = (await (timeoutMs ? rpcT(call, timeoutMs) : call)) as {
    surface_id: number;
  };
  await makePane(r.surface_id, "", socket); // 자동 제목 — 곧 refreshPaneTitles가 현재 경로로 채움
  refreshPaneTitles();
  // ★0.14.41(U4-A5① · 리뷰1 #6): 새 pane 은 다음 10초 폴링까지 신호가 없어 탭 점이 회색 '?미확인 1'로 깜빡인다 —
  //   생성 직후 1회 당겨 온다(소켓별 in-flight 가드가 겹친 조회를 막는다 · 결과를 기다리지 않는다 · 새 주기 0).
  void refreshSidebarStatus().catch(() => {});
  return r.surface_id;
}

// 새 pane 시작 경로 = 홈 디렉터리 (cwd=null → 데몬 기본값 home_dir — 오너 결정 2026-07-06:
// 피닉스 복원 후에도 새 워크스페이스·pane은 항상 홈에서 시작. 첫 pane 경로 상속 폐기)

async function actionNew() {
  // ★P1-3: 리셋 진행/완료(래치) 중에는 새 pane 을 만들지 않는다. 종전엔 완료 후 '나중에'를
  // 고른 사용자가 + New·Split 를 눌러도 **토스트 하나 없이 무반응**이라 앱이 죽은 것처럼 보였다.
  if (daemonActionBlocked()) return;
  if (current()?.pending) return; // 부서 데몬 준비 중(빈 socket placeholder) — surface 생성 금지(기본 데몬 고아 차단)
  // ★P17: the new shell belongs to the tab the action STARTED in (a seat tab hands it to its department tab) and is placed there after the
  //   await, whatever the owner selected meanwhile; the selection follows only if the owner did not move.
  const from = current();
  const home = shellHome(from);
  if (!home) return; // a seat tab with no department tab: no second pane may enter it
  const sid = await newSurface(null, home.socket);
  // Recheck the destination after the await. With no live destination on its socket the shell
  // may remain unplaced: the returned SID cannot prove which daemon incarnation created it.
  const ws =
    workspaces.includes(home) && !home.deleting
      ? home
      : workspaces.find((w) => !w.seat && !w.pending && !w.deleting && (w.socket ?? undefined) === (home.socket ?? undefined));
  if (!ws) return;
  const stayed = current() === from;
  if (stayed) activeWs = workspaces.indexOf(ws);
  // ★U3(0.14.41): 대표가 있는 탭이면 대표 칸 밖(오른쪽 2/3)에 균등 몫으로 — 대표 1/3 유지. 대표 없는 탭은 종전 규칙
  //   그대로(오른쪽 반반 · 반박 U3 D12). 새 셸은 역할 없음(null), 기존 칸은 역할 기억으로 대표를 알아본다.
  ws.tree = placeSeatSafe(ws.tree, sid, bareSeat(sid), !!ws.layoutManual);
  showNewShell(ws, sid, stayed); // ★P17: a tab the owner is not looking at is not re-mounted
}

async function actionSplit(dir: "row" | "col") {
  if (daemonActionBlocked()) return; // ★P1-3: 리셋 진행/완료 중 분할 차단(무반응 금지)
  const ws = current();
  // stale focusedSid 검증 — 트리에 없는 대상을 분할하면 replaceNode가 무음 no-op 되어
  // 보이지 않는 고아 surface(살아있는 PTY)가 생긴다
  if (ws.seat || focusedSid == null || !ws.tree || !collectSids(ws.tree).includes(focusedSid)) { // ★P17: a seat tab is never split
    return actionNew();
  }
  const target = focusedSid;
  const sid = await newSurface(null, ws.socket);
  if (!workspaces.includes(ws) || ws.deleting) return;
  if (!ws.tree || !collectSids(ws.tree).includes(target)) {
    // await 사이에 대상이 닫힌 경우 — 루트에 덧붙여 고아를 만들지 않는다
    ws.tree = ws.tree
      ? { type: "split", dir, a: ws.tree, b: { type: "pane", sid } }
      : { type: "pane", sid };
  } else {
    ws.tree = replaceNode(ws.tree, target, (old) => ({
      type: "split",
      dir,
      a: old,
      b: { type: "pane", sid },
    }));
  }
  showNewShell(ws, sid, true); // ★P17: with the owner on another tab nothing is re-mounted
}

async function actionClose() {
  const ws = current();
  if (focusedSid == null || !ws.tree || !collectSids(ws.tree).includes(focusedSid)) return; // ★P17 R2 M1: only a pane the shown tab holds
  const sid = focusedSid;
  const socket = ws.socket;
  try {
    await closePane(sid, socket);
  } catch (e) {
    toast("watchdog", "pane 종료 실패", String(e).slice(0, 300));
    return;
  }
  render();
  if (focusedSid != null) setFocus(focusedSid);
}

// 데몬에서 사라진(종료·닫힘·reap) surface의 UI pane을 자동 제거 — 멱등(이미 없으면 무동작).
// 데몬이 close_surface 하지 않은 자력종료라도 즉시 정리해 죽은 pane이 쌓이지 않게 한다.
// 복구는 보존: 60s grace 내 node-recover로 surface가 되살아나면 refreshPaneTitles 폴링이 재입양한다.
// pane 하나를 트리에서 떼고 런타임·포커스·신호 캐시를 함께 정리한다(렌더는 호출측 몫).
// ★왜 뽑았나: 유령 수렴이 트리에서만 떼고 focus·신호 캐시를 정리하지 않아, 활성 워크스페이스의
// pane 이 전부 정리되면 focusedSid 가 파괴된 pane 을 계속 가리켰다(이후 split·입력이 그 위로 간다).
// Confirmed user close and purge share this socket-qualified cleanup with lifecycle
// events. A failed close never reaches it; another workspace's newer focus survives.
function detachPane(sid: number, socket?: string): void {
  const sameSock = (w: Workspace) => (w.socket ?? undefined) === (socket ?? undefined);
  destroyPaneRuntime(sid, socket);
  for (const ws of workspaces) {
    if (sameSock(ws) && ws.tree != null && collectSids(ws.tree).includes(sid)) {
      ws.tree = replaceNode(ws.tree, sid, () => null);
    }
  }
  nodeSig.delete(`${socket}#${sid}`); // 사이드바 신호 캐시도 같이 — 10초 폴링을 기다리지 않는다
  seatAccts.delete(`${socket}#${sid}`); // ★0.14.45 좌석 계정 캐시도 같이
  // 포커스 이동은 죽은 pane이 '활성 ws(동일 socket)' 소속일 때만 — 타부서 동일 sid 종료가 현 포커스를 오해제하지 않게.
  if (focusedSid === sid && (current()?.socket ?? undefined) === (socket ?? undefined))
    focusedSid = collectSids(current()?.tree ?? null)[0] ?? null;
}

function removeDeadPane(sid: number, socket?: string, hold = false) {
  const sameSock = (w: Workspace) => (w.socket ?? undefined) === (socket ?? undefined);
  const inLayout = workspaces.some((w) => sameSock(w) && w.tree != null && collectSids(w.tree).includes(sid));
  if (!panes.has(paneKey(sid, socket)) && !inLayout) return; // 이미 정리됨
  // ★U2(0.14.41): 종료(exited)·수거(reaped)된 **역할 칸**은 떼지 않고 구멍으로 보류한다 — 같은 역할의 새 창
  //   (node-recover·phoenix·재부팅 복원)이 그 칸에 결속된다. 의도된 닫기(closed — 사용자·전출 원본·TTL)와
  //   역할 기억이 없는 칸(셸)·일회용 좌석은 종전대로 뗀다. Windows 셧다운에서 자식이 먼저 죽어 exited 가
  //   기억을 지우던 경로(반박 U2 §3-2)도 이것으로 닫힌다.
  if (!(hold && holdRolePane(sid, socket, Date.now() + ROLE_SLOT_GRACE))) {
    detachPane(sid, socket);
    reanchorAuto(socket);
  }
  render();
  if (focusedSid != null) setFocus(focusedSid);
}

// ★U2(0.14.41): 역할을 기억한 칸이 창을 잃으면 칸째 떼지 않고 **구멍**(음수 sid · 같은 자리·같은 비율)으로 남긴다.
// 역할 기억이 없거나(셸) 일회용이면 false → 호출측이 종전대로 뗀다. 어떤 실패도 false(종전 경로)로 떨어진다.
// until = 보류 기한(ms) — 그 동안은 스피너와 [새 셸 열기]/[칸 비우기] 손잡이가 보이고, 지나면 화면에서만 접힌다.
function holdRolePane(sid: number, socket: string | undefined, until: number | null): boolean {
  try {
    const sameSock = (w: Workspace) => (w.socket ?? undefined) === (socket ?? undefined);
    let held = false;
    for (const ws of workspaces) {
      if (!sameSock(ws) || !ws.tree) continue;
      const hole = nextHoleSid(workspaces.map((w) => w.tree));
      const next = holdPane(ws.tree, sid, hole);
      if (!next) continue;
      ws.tree = next;
      held = true;
      if (until != null) holeUntil.set(paneKey(hole, socket), until);
    }
    if (!held) return false;
    destroyPaneRuntime(sid, socket);
    nodeSig.delete(`${socket}#${sid}`);
    seatAccts.delete(`${socket}#${sid}`); // ★0.14.45
    if (focusedSid === sid && (current()?.socket ?? undefined) === (socket ?? undefined))
      focusedSid = collectSids(current()?.tree ?? null)[0] ?? null;
    return true;
  } catch {
    return false;
  }
}

// ★U3(0.14.41): 자동 경로의 제거(종료 이벤트·유령 수렴·보류 만료) 뒤 **비수동** 탭의 오른쪽 컬럼을 다시 균등으로
// (맨 끝이 아닌 컬럼이 빠지면 한쪽으로 쏠리던 폭 · 반박 U3 D7). 대표 1/3 은 제거로 줄지 않는다(형제로 접힐 뿐).
// 역할은 모르면 칸의 기억으로 본다. 실패하면 원 트리(anchorHeadSafe) — 화면을 막지 않는다.
function reanchorAuto(socket: string | undefined | null, roleOf: RoleOf = () => undefined): void {
  for (const w of workspaces) {
    if (socket !== null && (w.socket ?? undefined) !== (socket ?? undefined)) continue;
    if (w.layoutManual || !w.tree) continue;
    w.tree = anchorHeadSafe(w.tree, roleOf);
  }
}

// ★U2(0.14.41): 데몬이 재기동했다(유령 수렴) — 저장된 세대는 더는 이 트리의 sid 를 말하지 않는다. '모름'으로
// 내려 두면 다음 기동이 생존 판정 + 역할 충돌 검사로 본다(같은 세대라고 오판해 옛 sid 를 믿지 않게).
function forgetDaemonEpoch(socket: string | undefined): void {
  for (const w of workspaces) if ((w.socket ?? undefined) === (socket ?? undefined)) w.daemonEpoch = undefined;
}

// ★U2(0.14.41): 트리에서 사라진 구멍의 보류 기한을 치운다(결속·위생·정렬·탭 닫기 뒤) — 남겨 두면 만료 때
// 쓸데없는 재렌더가 한 번 돈다. 키의 sid 는 마지막 '#' 뒤다(소켓 경로에 '#' 이 있어도 안전).
function pruneHoleUntil(): void {
  const present = new Set<string>();
  for (const w of workspaces) for (const h of holeSidsOf(w.tree)) present.add(paneKey(h, w.socket));
  for (const k of [...holeUntil.keys()]) if (!present.has(k)) holeUntil.delete(k);
}

// ---------- ★P17 seat tab ----------
// Owner's two sentences: a Codex seat is not in the shared split; it has a seat tab that is the whole terminal area. A department is owned by its
// ORDINARY tabs only: a seat tab never keeps a daemon alive, never counts as the socket's tab, and goes down with its department.
function isCodexRow(s: { agent?: string | null }): boolean {
  return s.agent === "codex";
}
function seatTabsOf(socket: string | undefined): Workspace[] {
  return workspaces.filter((w) => w.seat && (w.socket ?? undefined) === (socket ?? undefined));
}
/** Fill the same-role seat hole or insert a new seat tab, and return the changed tab's ID.
 *  The pane runtime exists already; no second pane ever enters a seat tab. The selection stays on the same tab. */
function placeCodexSeat(sk: string | undefined, sid: number, role: string | null | undefined, title?: string): number {
  const r = sanitizeRole(role);
  const holeOf = (n: Node | null): number | undefined =>
    !n ? undefined : n.type === "pane" ? (n.sid < 0 && n.role === r ? n.sid : undefined) : (holeOf(n.a) ?? holeOf(n.b));
  if (r !== undefined) {
    for (const w of seatTabsOf(sk)) {
      const hole = w.deleting ? undefined : holeOf(w.tree);
      const filled = hole === undefined ? null : fillHole(w.tree, hole, sid, r);
      if (hole === undefined || !filled) continue;
      w.tree = filled;
      holeUntil.delete(paneKey(hole, sk));
      return w.id;
    }
  }
  const home = workspaces.find((w) => !w.seat && !w.pending && (w.socket ?? undefined) === (sk ?? undefined));
  const ws: Workspace = {
    id: wsCounter++,
    name: r ?? (title?.trim() || "Codex"),
    tree: r === undefined ? { type: "pane", sid } : { type: "pane", sid, role: r },
    seat: true,
    layoutManual: false,
    daemonEpoch: home?.daemonEpoch,
  };
  if (sk) ws.socket = sk;
  let last = -1;
  workspaces.forEach((w, i) => {
    if ((w.socket ?? undefined) === (sk ?? undefined)) last = i;
  });
  workspaces.splice(last + 1, 0, ws);
  if (last + 1 <= activeWs) activeWs += 1;
  return ws.id;
}
/** App start (after the merge, before any mount) and the 3 s tick (★P17 U1): a live Codex seat that sits in an ordinary tab's split moves to a
 *  seat tab. A pure tree edit: no runtime function, no RPC, no render; the selection stays on the same tab. Runs again as a no-op (the sid is
 *  then in a seat tab). A tab being deleted is left alone (its seats go with it). */
function extractCodexToSeatTabs(
  rowsBySock: Map<string | undefined, { surface_id: number; title?: string; role?: string | null; agent?: string | null; exited?: boolean }[]>,
): number {
  let moved = 0;
  for (const [sk, rows] of rowsBySock) {
    for (const s of rows) {
      if (s.exited || !isCodexRow(s)) continue;
      const src = workspaces.find(
        (w) => !w.seat && !w.deleting && (w.socket ?? undefined) === (sk ?? undefined) && w.tree != null && collectSids(w.tree).includes(s.surface_id),
      );
      if (!src || !src.tree) continue;
      src.tree = replaceNode(src.tree, s.surface_id, () => null);
      placeCodexSeat(sk, s.surface_id, s.role, s.title);
      moved++;
    }
  }
  return moved;
}
/** ★R1: an emptied seat tab (no pane, or only holes whose wait is over) leaves the list BEFORE render() decides what to mount, so the selection and
 *  the mounted host are decided together. Called at the top of render() only; the tab-bar-only path never removes a tab. */
function pruneEmptySeatTabs(): void {
  const gone = workspaces.filter((w) => w.seat && !w.deleting && !nodeShown(w.tree, holeShownFor(w.socket)));
  if (!gone.length || gone.length === workspaces.length) return;
  const cur = workspaces[activeWs];
  const curIdx = activeWs;
  for (const w of gone) workspaces.splice(workspaces.indexOf(w), 1);
  if (cur && !gone.includes(cur)) {
    activeWs = workspaces.indexOf(cur);
    return;
  }
  // the selected seat tab left: its department tab, else the tab now at its place
  const homeIdx = cur ? workspaces.findIndex((w) => !w.seat && (w.socket ?? undefined) === (cur.socket ?? undefined)) : -1;
  activeWs = homeIdx >= 0 ? homeIdx : Math.min(curIdx, workspaces.length - 1);
}
/** App start, after the ghost department drop: a seat tab whose socket has no ordinary tab belongs to no department any more. Never empties the list. */
function dropOrphanSeatTabs(): number {
  const orphans = workspaces.filter((w) => w.seat && !workspaces.some((o) => !o.seat && (o.socket ?? undefined) === (w.socket ?? undefined)));
  if (!orphans.length || orphans.length === workspaces.length) return 0;
  const cur = workspaces[activeWs];
  for (const w of orphans) {
    for (const sid of collectSids(w.tree)) detachPane(sid, w.socket);
    workspaces.splice(workspaces.indexOf(w), 1);
  }
  activeWs = cur && !orphans.includes(cur) ? workspaces.indexOf(cur) : Math.min(activeWs, workspaces.length - 1);
  return orphans.length;
}
/** New / Split: the tab a new shell goes to. A seat tab hands it to the department tab of its socket; none -> undefined. */
function shellHome(w: Workspace): Workspace | undefined {
  if (!w.seat) return w;
  return workspaces.find((o) => !o.seat && !o.pending && !o.deleting && (o.socket ?? undefined) === (w.socket ?? undefined));
}
/** A department's ending takes its seat tabs: mark them (adoption guard, released by the caller), then remove them once the department is gone. */
function takeSeatTabs(socket: string | undefined): Workspace[] {
  const t = socket ? seatTabsOf(socket) : [];
  for (const w of t) w.deleting = true;
  return t;
}
function dropSeatTabs(tabs: Workspace[]): void {
  for (const w of tabs) {
    const i = workspaces.indexOf(w);
    if (i < 0) continue;
    workspaces.splice(i, 1);
    if (i < activeWs) activeWs -= 1;
  }
}
/** ★R2: the default daemon has a seat tab but no ordinary tab of its own - the seat tab would be an orphan (New/Split from it do nothing, new rows have no home). */
function defaultOwnerLost(): boolean {
  return workspaces.some((w) => w.seat && !w.socket) &&
    !workspaces.some((w) => !w.pending && !w.seat && w.socket == null);
}
/** After a close path removed tabs: the base's "an empty list gets a tab, selected" plus the default-owner repair. The repair tab joins the list WITHOUT
 *  taking selection or focus (the owner is on another live tab); only an empty list has no selected tab, and then the new tab is selected as in the base. */
async function restoreDefaultOwner(): Promise<void> {
  if (workspaces.length === 0) {
    await addWorkspace(); // addWorkspace가 activeWs를 설정
    return;
  }
  activeWs = Math.min(activeWs, workspaces.length - 1);
  if (defaultOwnerLost()) await addWorkspace(false);
}
/** New / Split placed a shell in `ws`: draw it only when `ws` is the tab on screen. With another tab on screen a full render() would detach the owner's
 *  terminal and can drop his typing - the tab bar and the saved layout learn of the new pane, nothing else. */
function showNewShell(ws: Workspace, sid: number, takeFocus: boolean): void {
  if (current() === ws) {
    render();
    if (takeFocus) setFocus(sid);
  } else {
    renderWsTabs();
    saveLayout();
  }
}

// ---------- 승인 Feed (Control Center 탭) ----------

interface FeedItem {
  request_id: string;
  kind: string;
  title: string;
  body: string;
  surface_id: number | null;
  status: string;
  decision: string | null;
  // W3: cysd가 title·body에서 파생한 위험 클래스("auto"|"high"|"human") + 자동결재 라우팅 여부.
  risk_class?: string | null;
  auto_route?: boolean;
  // 데몬이 스스로 발행한 항목인가 — cysd 의 feed.list 가 실어 주는 **파생 필드**(진리원 =
  // state::is_daemon_issued). 아래 isDaemonDetectedApproval 하나만 읽는다.
  // optional 인 이유는 구 데몬 프로세스가 살아 있는 스큐뿐이다(그 경우의 폴백도 그 함수에 있다).
  daemon_issued?: boolean;
  // ★0.14.44 C3 — 데몬 feed.list 의 파생 칸(옛 데몬은 없다): 이 항목의 결정을 기다리는 연결이 지금 있는가 · 올린 좌석이 살아 있는가(모르면 null).
  //   표지·「확인」·「모두 확인」의 판정은 feedclass.ts 의 순수 함수가 한다(칸이 없으면 전부 '아니오' = 종전 화면).
  waiter?: boolean | null;
  publisher_alive?: boolean | null;
}
// ★0.14.44 C2 — 한 항목이 어느 데몬에서 왔는가. socket 이 없으면 본부(종전) · 있으면 그 부서 소켓(응답에도 이 소켓을 쓴다 — 열쇠 = (소켓, request_id)).
interface FeedOrigin {
  socket?: string;
  label: string;
  replyable: boolean;
}

// '데몬이 화면 패턴으로 감지해 올린 승인 항목'인가 — CC 패널(refreshFeed)과 커맨드 팔레트의
// 'feed 승인' 액션이 **같은 술어**를 써야 한다(팔레트가 패널에서 없앤 기만 버튼을 되살리던
// 결함의 수리 · 적대검증 2R major). 그래서 한 곳에 둔다.
//
// ★판별 기준 = **서버가 실어 준 사실**(2026-08-17 교체 — 성찰3 설계렌즈 major):
//   feed.list 응답의 파생 필드 `daemon_issued` 를 읽는다. 그 값의 정의처는 데몬의
//   `state::is_daemon_issued`(접두 상수 DAEMON_REQ_PREFIX) 하나이고, 데몬 자신의 세 소비자
//   (has_pending_daemon_approval · pending_daemon_approvals · governance 의 approval.stalled
//   스캔)도 같은 함수를 지난다. 종전에는 이 UI 가 `request_id.startsWith("daemon-")` 로 접두를
//   **재파싱**했다 — 교차 모듈 계약이 진리원 없는 매직 스트링 복제로 표현돼 있었다.
//   (그 자리의 종전 주석은 '서버 필드는 쓸 수 없다 — feed.list 가 직렬화하지 않는다'고 적었는데,
//    같은 라운드가 그 handlers.rs 를 편집하고 있었으므로 전제 자체를 없애는 편이 옳았다.)
// ★위조 불가: 데몬이 feed.push 경로에서 그 접두를 예약 네임스페이스로 거부한다(handlers.rs —
//   `request_id prefix 'daemon-' is reserved`). ∴ 이 분류는 클라이언트가 만들 수 없다.
// ★필드 부재 시(구 데몬이 살아 있는 스큐: cysd 는 GUI 와 수명이 달라 예전 프로세스가 계속 떠
//   있을 수 있다) — `daemon_issued === undefined` 면 **fail-closed** 로 접두를 본다.
//   오판 방향이 안전한 쪽이기 때문이다: true 로 잘못 보면 그 항목은 Allow 버튼 대신 점프·치우기
//   경로로 가고(승인 위조 0), false 로 잘못 보면 팔레트가 아무 효과 없는 승인을 시도한다(W-4 결함
//   재현). ∴ 모르면 데몬 항목으로 취급한다. 그 폴백 한 줄(feedclass.ts)이 저장소에 남은
//   마지막 접두 리터럴이다.
// ※ 특례 보존: ceo-promote-request 는 kind 가 달라 이 술어에 걸리지 않는다(Allow 경로 그대로).
// ★W4-B: 판정 본체는 feedclass.ts(classifyPendingFeed)로 이동했다 — cycle-verify 부류
//   신설과 함께 패널·팔레트 공용 술어를 **테스트 가능한 순수 모듈**로 격상(bun test 핀).
//   이 함수는 기존 호출처를 위한 얇은 위임이다(의미 무변경).
function isDaemonDetectedApproval(i: FeedItem): boolean {
  return classifyPendingFeed(i) === "daemon-detected";
}

// 승인 Feed는 Control Center의 '승인 Feed' 탭으로 편입됨(독립 패널 폐기).
// 여는 동작 = CC 패널 오픈 + 탭 활성(setCcTab이 refreshFeed 호출).
function openFeed() {
  if (!ccOpen) setCcOpen(true);
  setCcTab("feed");
}

// 승인 자동 화면전환 유예: master/CEO가 이 시간 안에 자동 승인(reply)하면 전환하지 않는다.
// 유예 후에도 pending인 항목 = 사람 수동 승인 필요 → 그때만 승인 Feed 탭으로 전환.
// ★0.14.41(리뷰1 #1): 유예 상수(30초·90초·상한 300초)의 정의처는 probefail.ts 하나다(시뮬레이션이 실제 값으로 상한을 잰다).

// W3.4: CEO 좌석이 살아서 생성 중(working·저idle)이면 결재 심의가 진행 중으로 본다 —
// nodeSig(refreshSidebarStatus가 org_status에서 채움)를 재갱신한 뒤 판정한다.
async function ceoIsActivelyGenerating(): Promise<boolean> {
  await refreshSidebarStatus(false, true).catch(() => {});
  // ★0.14.41(U12): 빈 자리 CEO 는 '생성 중'이 아니다 · 낡은 신호(응답 없는 소켓·사라진 좌석)는 판정에 안 쓴다.
  //   agent_alive=null 자체는 종전대로 '모름'(사망 아님 · M1). CEO 신호 부재·전부 낡음 = 비활성 → 즉시 전환(사람 소환).
  //   판정 본체는 seatsig.ts ceoActiveFromSigs(리뷰1 #1 — 루프까지 순수 함수로 올려 bun test 가 잰다).
  return ceoActiveFromSigs(nodeSig.values(), Date.now(), SIG_STALE_MS_UI);
}

// autoRoute=true면 90초 기본 + CEO 활성 시 wait timeout 내 동적 연장, 아니면 30초 고정.
// ★0.14.41(U4-A5③): feed_list 조회 실패(null)는 '이미 결재됨'이 아니다 — FEED_LOOKUP_RETRY_MS 뒤 **1회만** 다시 보고
//   그래도 실패면 승인 Feed 를 연다(보여 주는 쪽으로 실패). 요청당 타이머는 항상 1개.
// ★리뷰1 #1: 재예약·재시도 상한·연장 조건은 전부 probefail.ts makeFeedSwitchScheduler 안에 있다 — 여기는 의존성만 꽂는다.
//   (종전엔 main.ts 의 재예약 인자 한 글자(true→false)가 테스트 녹색인 채 무한 재조회를 열 수 있었다.)
//   bun test 가 이 스케줄러를 가짜 타이머로 전수 시뮬레이션해 타이머 수(최악 8)·총 경과 상한을 잰다.
const feedSwitchScheduler = makeFeedSwitchScheduler({
  setTimer: (fn, ms) => setTimeout(fn, ms),
  feedList: () => invoke("feed_list", { status: null }),
  ceoActive: ceoIsActivelyGenerating,
  open: openFeed,
});
function scheduleFeedSwitchIfStillPending(requestId: string, autoRoute = false): void {
  feedSwitchScheduler(requestId, autoRoute);
}

// ---------- file tree (오른쪽 섹션 — 선택한 surface의 폴더 탐색) ----------

let ftOpen = false;
let ftRoot: string | null = null;
let ftPinned = false; // F5: 수동 재루팅(더블클릭/메뉴) 시 true — live_cwd 자동 추종 일시 해제
const ftExpanded = new Set<string>(); // 펼쳐진 하위 폴더 경로

function setFtOpen(open: boolean) {
  ftOpen = open;
  document.getElementById("ft-panel")!.hidden = !open;
  if (open) updateFtRoot(); // pane 폭 변화는 ResizeObserver가 자동 보정
}

// 포커스된 surface의 현재 경로를 트리 루트로 — 포커스 이동·cd 모두 추적.
// 수동 핀(ftPinned) 중엔 정지 — 다음 틱의 live_cwd 추종이 수동 이동을 되돌리는 경합 차단(F5).
async function updateFtRoot() {
  if (!ftOpen || focusedSid == null || ftPinned) return;
  try {
    const r = (await invoke("list_surfaces", { socket: current()?.socket })) as {
      surfaces: { surface_id: number; live_cwd: string | null }[];
    };
    const cwd = r.surfaces.find((s) => s.surface_id === focusedSid)?.live_cwd ?? null;
    if (cwd && cwd !== ftRoot) {
      ftRoot = cwd;
      ftExpanded.clear();
      renderFileTree();
    }
  } catch {
    /* 다음 틱에 */
  }
}

// F5: 수동 재루팅 — 핀을 세워 자동 추종을 멈춘다(헤더 📌 클릭 = 추종 복귀).
function setFtRoot(dir: string, pinned: boolean) {
  ftRoot = dir;
  ftPinned = pinned;
  ftExpanded.clear();
  renderFileTree();
}

async function renderFileTree() {
  const body = document.getElementById("ft-body")!;
  const label = document.getElementById("ft-root-label")!;
  if (!ftRoot) {
    body.innerHTML = "";
    label.textContent = "파일";
    return;
  }
  label.textContent = (ftPinned ? "📌 " : "") + (baseName(ftRoot) || ftRoot);
  label.title = ftPinned ? `${ftRoot}\n📌 고정됨 — 클릭하면 pane 경로 자동 추종으로 복귀` : ftRoot;
  label.onclick = ftPinned
    ? () => {
        ftPinned = false;
        void updateFtRoot();
        renderFileTree();
      }
    : null;
  // F4: 루트 전체 경로 상시 표시(헤더 서브라인) — "어디에 있는지"를 우클릭 없이도 보이게
  let pathLine = document.getElementById("ft-path");
  if (!pathLine) {
    pathLine = document.createElement("div");
    pathLine.id = "ft-path";
    document.getElementById("ft-head")!.after(pathLine);
  }
  pathLine.textContent = ftRoot;
  pathLine.title = ftRoot;
  const frag = await buildDirNodes(ftRoot, 0);
  body.innerHTML = "";
  // F5: 상위 폴더 행 — 더블클릭으로 한 단계 위로(단일 클릭 무동작 = 오클릭 방지).
  // parent===ftRoot(루트 "/"·"C:\")면 생략 — 자기 자신으로의 루프 방지.
  const parent = splitPath(ftRoot).parent;
  if (parent && parent !== ftRoot) {
    const up = document.createElement("div");
    up.className = "ft-row dir";
    up.style.paddingLeft = "8px";
    up.textContent = "▴ ..";
    up.title = `${parent} — 더블클릭으로 이동`;
    up.addEventListener("dblclick", () => setFtRoot(parent, true));
    body.appendChild(up);
  }
  body.appendChild(frag);
}

async function buildDirNodes(dir: string, depth: number): Promise<DocumentFragment> {
  const frag = document.createDocumentFragment();
  let entries: { name: string; is_dir: boolean }[] = [];
  try {
    entries = (await invoke("list_dir", { path: dir })) as { name: string; is_dir: boolean }[];
  } catch (e) {
    // ★(0.14.41 · U18) macOS 폴더 접근 권한으로 막힌 폴더를 **빈 폴더처럼** 보이지 않게 한다(조용한
    //   실패 — 조사 U14 A5 · 반박 U18 M-3). 표시 전용 한 줄이고 누르면 「파일 및 폴더」를 연다.
    //   다른 오류(부재·EACCES·Windows)는 종전대로 빈 목록이다.
    if (IS_MACOS && isMacFolderPermissionError(e)) {
      const row = document.createElement("div");
      row.className = "ft-row ft-blocked";
      row.style.paddingLeft = `${8 + depth * 14 + 14}px`;
      row.textContent = FT_BLOCKED_TEXT;
      row.title = dir;
      row.addEventListener("click", () => openPrivacySettings("files"));
      frag.appendChild(row);
    }
    return frag;
  }
  for (const ent of entries) {
    const full = dir === "/" ? `/${ent.name}` : `${dir}/${ent.name}`;
    const row = document.createElement("div");
    row.className = "ft-row" + (ent.is_dir ? " dir" : "");
    // 폴더 화살표만큼 파일을 더 들여 이름 시작선을 맞춘다
    row.style.paddingLeft = `${8 + depth * 14 + (ent.is_dir ? 0 : 14)}px`;
    row.textContent = ent.is_dir ? `${ftExpanded.has(full) ? "▾" : "▸"} ${ent.name}` : ent.name;
    row.title = full;
    row.addEventListener("click", () => {
      // 드래그로 소비된 mousedown의 후행 click 억제 — 펼침/열기 오발 방지(F2)
      if (ftDragConsumed) {
        ftDragConsumed = false;
        return;
      }
      if (ent.is_dir) {
        if (ftExpanded.has(full)) ftExpanded.delete(full);
        else ftExpanded.add(full);
        renderFileTree();
      } else {
        void openPathChecked(full); // F1: 실패 가시화 + 실행형 확인
      }
    });
    if (ent.is_dir) row.addEventListener("dblclick", () => setFtRoot(full, true)); // F5(D2b)
    row.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      ftContextMenu(e, full, ent.is_dir); // F3
    });
    row.addEventListener("mousedown", (e) => {
      if (e.button === 0) startFtDrag(e, full); // F2: pane으로 드래그해 경로 주입
    });
    frag.appendChild(row);
    if (ent.is_dir && ftExpanded.has(full)) frag.appendChild(await buildDirNodes(full, depth + 1));
  }
  return frag;
}

// F1: 파일 열기 — 실패 무음 금지(feed_reply dead-button 수리와 동일 처방).
// 실행형 파일은 백엔드가 executable_confirm으로 거절 → 확인 후 force 재호출(fail-closed).
async function openPathChecked(full: string) {
  try {
    await invoke("open_path", { path: full });
  } catch (e) {
    if (String(e).includes("executable_confirm")) {
      const ok = await confirmModal(
        "실행 파일 열기",
        `${full}\n\n실행 권한이 있는 파일입니다 — 기본 앱으로 여는 대신 실행될 수 있습니다. 계속하시겠습니까?`,
        "열기",
      );
      if (!ok) return;
      await invoke("open_path", { path: full, force: true }).catch((e2) =>
        toast("watchdog", "파일 열기 실패", String(e2)),
      );
    } else {
      toast("watchdog", "파일 열기 실패", String(e));
    }
  }
}

// 클립보드 복사 — WKWebView에서 navigator.clipboard가 거부될 수 있어 execCommand 폴백.
function copyPath(s: string) {
  const fallback = () => {
    const ta = document.createElement("textarea");
    ta.value = s;
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand("copy");
    ta.remove();
    if (ok) toast("feed", "경로 복사됨", s);
    else toast("watchdog", "경로 복사 실패", "클립보드 접근이 거부되었습니다");
  };
  if (navigator.clipboard?.writeText) {
    navigator.clipboard.writeText(s).then(() => toast("feed", "경로 복사됨", s), fallback);
  } else fallback();
}

// F3: 파일 트리 컨텍스트 메뉴 — 확장 가능 항목 배열(도메인 액션 추가 = 원소 추가).
// 삽입 대상 pane을 라벨에 명시해 오배달 인지를 차단한다(현재 ws의 pane 나열).
function ftContextMenu(e: MouseEvent, full: string, isDir: boolean) {
  const sock = current()?.socket;
  const items: { label: string; action: () => void; disabled?: boolean }[] = [
    { label: full, action: () => {}, disabled: true }, // F4: 경로 표시(아래 복사와 짝)
    { label: "경로 복사", action: () => copyPath(full) },
  ];
  if (!isDir) items.push({ label: "열기", action: () => void openPathChecked(full) });
  items.push({
    label: "Finder에서 보기",
    action: () =>
      void invoke("reveal_path", { path: full }).catch((err) =>
        toast("watchdog", "Finder 표시 실패", String(err)),
      ),
  });
  for (const sid of collectSids(current()?.tree ?? null).slice(0, 6)) {
    const rt = panes.get(paneKey(sid, sock));
    if (!rt) continue;
    const name = rt.titleEl.textContent || `surface ${sid}`;
    items.push({ label: `➤ ${name} 에 경로 삽입`, action: () => void injectPathsToPane(rt, [full]) });
  }
  if (isDir) {
    items.push({ label: "패널 루트를 여기로", action: () => setFtRoot(full, true) });
    items.push({
      label: "cd 텍스트 삽입(전송 없음)",
      action: () => {
        // ★P17 R2 M1: only a pane the shown tab holds
        const rt = focusedSid != null && collectSids(current()?.tree ?? null).includes(focusedSid) ? panes.get(paneKey(focusedSid, sock)) : undefined;
        if (!rt) return toast("watchdog", "삽입 대상 없음", "포커스된 pane이 없습니다");
        void injectRawToPane(rt, `cd ${shellQuote(full, /Windows/i.test(navigator.userAgent))}`);
      },
    });
  }
  showCtxMenu(e.clientX, e.clientY, items);
}

// F2: 경로 주입 파이프라인 — ①실존 재검증(스테일 트리 차단) ②스트리밍 가드 ③IME 가드
// ④형식 결정(에이전트=@멘션/미등록=셸 인용) ⑤주입+피드백. 자동 Return 없음 — 전송은 사람 몫.
async function injectPathsToPane(rt: PaneRuntime, paths: string[]) {
  for (let i = 0; i < paths.length; i++) {
    const p = paths[i];
    // Windows OS 드롭 경로는 "\" 구분 — splitPath가 양쪽 구분자를 인식(POSIX-only 파싱 회귀 방지)
    const { parent, name } = splitPath(p);
    let entries: { name: string }[] | null = null;
    let err: string | undefined;
    try {
      entries = (await invoke("list_dir", { path: parent })) as { name: string }[];
    } catch (e) {
      err = String(e);
    }
    const kind = classifyPathCheck(entries, name);
    if (kind !== "ok") {
      const t = pathCheckToast(kind, p, i, paths.length, err);
      toast("watchdog", t.name, t.detail);
      if (kind === "missing") void renderFileTree();
      return;
    }
  }
  if (isStreaming(rt.lastOutputAt(), Date.now())) {
    const ok = await confirmModal(
      "에이전트 응답 중",
      "대상 pane이 출력 중입니다. 지금 삽입하면 프롬프트가 섞일 수 있습니다. 그래도 삽입하시겠습니까?",
      "삽입",
    );
    if (!ok) return;
  }
  if (rt.imeBusy()) {
    toast("watchdog", "한글 조합 중", "조합을 끝낸 뒤 다시 시도해 주세요");
    return;
  }
  let r: {
    surfaces: { surface_id: number; live_cwd: string | null; role?: string | null; agent?: string | null }[];
  } | null;
  try {
    r = (await invoke("list_surfaces", { socket: rt.socket })) as typeof r;
  } catch {
    // 세션 목록 조회 실패 시 기존 셸 인용·절대경로 폴백을 유지한다.
    r = null;
  }
  const me = r?.surfaces.find((s) => s.surface_id === rt.sid);
  const agent = !!(me?.role || me?.agent);
  const isWin = /Windows/i.test(navigator.userAgent);
  await injectRawToPane(rt, insertionText(paths, { agent, isWin, cwd: me?.live_cwd ?? null }));
}

// 주입 공통부 — 성공 피드백(헤더 플래시+토스트)·실패 토스트(무음 삼킴 금지). 자동 Return 없음.
// ★R5 machineOrigin: 경로 문자열도 **UI 가 조립한 문안**이다(사용자가 자판으로 친 것이 아니다).
// 자동 Return 이 없어 보통은 사용자가 뒤에 문장을 이어 붙여 제출하므로 프롬프트 전문과는 매치되지
// 않지만, 판정 불가는 기록하는 쪽이 fail-closed 다(delivery.rs 불변식 ③).
async function injectRawToPane(rt: PaneRuntime, data: string) {
  try {
    await invoke("send_input", { socket: rt.socket, surfaceId: rt.sid, data, machineOrigin: true });
    rt.el.classList.add("inject-flash");
    setTimeout(() => rt.el.classList.remove("inject-flash"), 700);
    toast("feed", "경로 삽입됨", `${rt.titleEl.textContent || rt.sid} — Enter를 눌러야 전송됩니다`);
  } catch (e) {
    toast("watchdog", "삽입 실패", String(e));
  }
}

let ftDragConsumed = false; // 드래그로 소비된 mousedown의 후행 click 억제 플래그

// F2: 트리 행 드래그 — pane 위 드롭 시 경로 주입. startPaneDrag와 동일한 mouse 기반(6px 임계).
// 드롭이 pane을 직격하지 못하면 무동작+토스트 — 포커스 pane 폴백 오배달(footgun) 금지.
function startFtDrag(e0: MouseEvent, full: string) {
  const start = { x: e0.clientX, y: e0.clientY };
  let dragging = false;
  let ghost: HTMLElement | null = null;
  let over: PaneRuntime | null = null;
  const clearOver = () => {
    over?.el.classList.remove("drop-target");
    over = null;
  };
  const move = (e: MouseEvent) => {
    if (!dragging) {
      if (Math.abs(e.clientX - start.x) + Math.abs(e.clientY - start.y) < 6) return;
      dragging = true;
      ftDragConsumed = true;
      ghost = document.createElement("div");
      ghost.id = "drag-ghost";
      ghost.textContent = baseName(full) || full;
      document.body.append(ghost);
    }
    ghost!.style.left = `${e.clientX + 10}px`;
    ghost!.style.top = `${e.clientY + 10}px`;
    const el = (document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null)?.closest(
      ".pane",
    ) as HTMLElement | null;
    let rt: PaneRuntime | null = null;
    if (el) for (const cand of panes.values()) if (cand.el === el) rt = cand;
    if (rt !== over) {
      clearOver();
      over = rt;
      over?.el.classList.add("drop-target");
    }
  };
  const up = () => {
    window.removeEventListener("mousemove", move, true);
    window.removeEventListener("mouseup", up, true);
    ghost?.remove();
    const target = over;
    clearOver();
    if (!dragging) return;
    // click은 mouseup과 같은 엘리먼트에서만 발화 — pane 위에서 끝난 드래그는 행 click이 없어
    // 플래그가 잔류하면 다음 정상 클릭 1회를 오발 억제한다 → 태스크 큐에서 무조건 청소.
    setTimeout(() => {
      ftDragConsumed = false;
    }, 0);
    if (!target) {
      toast("watchdog", "드롭 취소", "pane 위에 놓아야 삽입됩니다");
      return;
    }
    void injectPathsToPane(target, [full]);
  };
  window.addEventListener("mousemove", move, true);
  window.addEventListener("mouseup", up, true);
}

// ★GUI 오퍼레이터 승인(오너 2026-07-15): feed_reply 실패 사유를 사용자 문구로 분류 — 기존
// `.catch(() => {})` 은폐가 "버튼이 죽은 것처럼" 보이게 해 진단을 지연시킨 결함의 수리.
// 백엔드가 "코드: 메시지" 형식으로 코드를 보존해 주므로 코드 문자열로 분류한다.
function feedReplyErrorText(e: unknown): string {
  const s = String(e);
  if (s.includes("self_approval_denied"))
    return "자기승인 차단(§3.2) — 발행자와 같은 프로세스의 승인은 거부됩니다. 데몬이 구버전이면 업데이트 후 다시 시도하세요.";
  // ★REVIEW1 m4: operator token 회전 경합(팩 재시작 등)에서 나는 코드 — Tauri 가 1회 재시도해도
  // 좁은 창을 못 넘기면 여기로 온다. 팀 제안처럼 "앱에서만 처리할 수 있는 항목"이면 재클릭이
  // 새 토큰으로 다시 붙는다(allocate 는 멱등이라 팀이 이미 만들어졌어도 다시 만들지 않는다).
  if (s.includes("owner_gui_required"))
    return "앱에서만 처리할 수 있는 항목입니다 — 다시 눌러 주세요(데몬 토큰이 막 바뀌었을 수 있습니다).";
  if (s.includes("department_removed")) return "삭제한 부서입니다 — 이 요청은 처리하지 않았습니다.";
  // ★0.14.44 C2: 백엔드가 응답을 보낼 수 없는 소켓(부서 등록부에 없음 · 토큰 폴더가 본부와 같음)을 거부한 코드.
  if (s.includes("socket_not_allowed")) return "이 부서의 항목은 앱에서 처리할 수 없습니다 — 해당 부서로 이동해 그 pane 에서 처리하세요.";
  if (s.includes("not_found")) return "항목을 찾을 수 없습니다(만료·삭제되었을 수 있음).";
  if (s.includes("already resolved")) return "이미 처리된 항목입니다.";
  return `전송 오류: ${s}`;
}

// '알림 치우기' 공용 배선(W4-B에서 단일 헬퍼로 추출 — 소비자 둘: daemon-detected ·
// cycle-verify). decision="dismissed"(판정 어휘 아님 — deny 카운터 비오염 근거는
// refreshFeed 의 daemon-detected 분기 주석)로 항목만 resolved 로 바꾼다.
// in-flight 이중클릭 차단 → finally 에서 재활성. ★재렌더는 여기서 부르지 않는다 —
// feed.item.resolved 이벤트가 refreshFeed 를 이미 부르므로(이벤트 핸들러의 feed 분기)
// 여기서 또 부르면 클릭 1회당 전체 재렌더가 2회 난다(N 건 정리 = O(N²) DOM 재구성).
// 배지 갱신은 이벤트 경로에도 있으나(refreshSidebarStatus) 데몬 이벤트 유실 대비로 남긴다
// — 그것은 목록 DOM 을 만들지 않아 비용이 다르다.
function wireFeedDismiss(dismiss: HTMLButtonElement, requestId: string, socket?: string) {
  dismiss.addEventListener("click", async () => {
    dismiss.disabled = true;
    try {
      await invoke("feed_reply", { requestId, decision: "dismissed", socket }); // socket 없음 = 본부(종전) · 부서 항목은 그 부서 소켓
    } catch (e) {
      toast("health", "알림 치우기 실패", feedReplyErrorText(e));
      refreshFeed(); // 실패 시엔 이벤트가 오지 않으므로 여기서 되돌린다(버튼 상태 복구)
    } finally {
      dismiss.disabled = false;
      refreshSidebarStatus(); // 해소 직후 집계 배지 즉시 갱신
    }
  });
}

// 대기 렌더 상한을 사용자가 명시적으로 푼 상태인가(아래 '더 보기' 버튼) — 되돌리는 경로는
// **정확히 둘**이다: ①feed 탭에 **진입**할 때(setCcTab 의 feed 분기) ②CC 패널을 **닫을 때**
// (setCcOpen 의 close 분기). 그 밖의 탭 이동은 되돌리지 않는다 — feed 탭이 아니면 refreshFeed
// 가 렌더 자체를 건너뛰므로(아래 `ccOpen && ccTab==="feed"` 가드) 비용이 발생하지 않는다.
// ※ ②는 2026-08-17에 **추가**했다. 종전 이 주석은 '패널을 닫으면 되돌린다'고 적었으나 그
//    코드가 없어 거짓 계약이었다(성찰3 설계렌즈 minor — 주석=계약 규약 위반).
let feedPendingExpanded = false;

// ★#4-b — '이 목록이 원리적으로 닿지 못하는 대기'를 **부서별 건수 + 이동 버튼**으로 그린다.
// 반환 = 그렇게 노출한 총 대기 수(0이면 아무것도 그리지 않는다).
//
// ★정직 유지(W-4 기만 버튼 금지와 같은 규율): 이 목록의 Allow/Deny 는 여전히 **기본 데몬 전용**
//   이다(feed_list·feed_reply 둘 다 default_socket 고정). 그래서 여기서 제공하는 것은 '처리'가
//   아니라 '이동'뿐이다 — 남의 데몬 항목을 처리하는 척하는 버튼을 만들면 W-4 가 없앤 기만 버튼을
//   되살리는 셈이다. 근본 수리는 feed_list/feed_reply 의 소켓 인지화이며 그 범위는 여전히 별건이다.
function renderOtherWorkspacePending(box: HTMLElement): number {
  const rows = deptPendingRows();
  const total = rows.reduce((n, r) => n + r.count, 0);
  if (total === 0) return 0;
  const warn = document.createElement("div");
  warn.className = "cc-empty";
  warn.textContent =
    `⚠ 다른 워크스페이스(부서 데몬)의 대기 ${total}건은 이 목록에서 처리할 수 없습니다 — ` +
    `아래에서 해당 부서로 이동해 그 pane 에서 처리하세요. (이 목록의 Allow/Deny 는 기본 데몬 전용입니다.)`;
  box.appendChild(warn);
  for (const r of rows) {
    const row = document.createElement("div");
    row.className = "feed-item pending";
    const title = document.createElement("div");
    title.className = "fi-title";
    title.textContent = `${r.label} — 대기 ${r.count}건`;
    const meta = document.createElement("div");
    meta.className = "fi-meta";
    // 소켓 **전체 경로**는 길어 줄을 넘긴다(.fi-meta 에 word-break 없음) — 부서 슬러그만
    // 보이고 전체 경로는 title 로 남긴다. 식별은 되게, 레이아웃은 안 깨지게.
    meta.textContent = deptSlugOfSocket(r.socket);
    meta.title = r.socket;
    // ★F6①: 이미 그 워크스페이스에 있으면 '이동'이 아니다 — 라벨이 실제 동작과 어긋나면
    //   사용자는 눌러 보고 나서야 안다. 상태에 맞춰 문구를 바꾼다(동작은 둘 다 '패널 닫기'로
    //   그 부서 pane 을 드러내는 것 — 이미 그 부서면 그게 유일하게 유용한 동작이다).
    const here = isActiveDeptSocket(workspaces, activeWs, r.socket);
    const go = document.createElement("button");
    go.textContent = here ? "지금 이 부서 — 패널 닫기" : "이 부서로 이동";
    go.title = here
      ? "이미 이 부서 워크스페이스입니다 — 패널을 닫아 pane 을 봅니다(승인은 그 pane 에서 직접)."
      : "해당 워크스페이스로 전환합니다 — 승인은 그 pane 에서 직접 처리하세요.";
    go.addEventListener("click", () => {
      // 전환에 성공하면 패널을 닫아 그 부서 pane 이 바로 보이게 한다(목록은 기본 데몬 것이라
      // 열어 둬도 내용이 바뀌지 않는다 — 열린 채면 '이동했는데 화면이 그대로'로 읽힌다).
      switch (switchToWorkspaceBySocket(r.socket)) {
        case "switched":
          setCcOpen(false);
          break;
        // ★F6②: **연결 중**(pending placeholder) 워크스페이스는 '닫힌 탭'이 아니다 —
        //   종전엔 `!w.pending` 조건 때문에 "탭이 이미 닫혔습니다"로 오안내했다. 전환은
        //   해 주되(그 탭이 준비 스피너를 보여준다) 상태를 사실대로 알린다.
        case "pending":
          setCcOpen(false);
          toast("feed", "부서 데몬 준비 중", `${r.label} 워크스페이스로 이동했습니다 — 기동이 끝나면 pane 이 나타납니다.`);
          break;
        case "missing":
          toast("feed", "이동 불가", `${r.label} 탭이 이미 닫혔습니다 — 부서를 다시 열어 주세요.`);
          break;
      }
    });
    row.append(title, meta, go);
    box.appendChild(row);
  }
  return total;
}

// ★0.14.44 C2 「그 화면으로 이동」 — 부서 워크스페이스로 바꾸고 그 좌석을 띄워 잠깐 강조한다(기존 inject-flash 재사용). 이미 닫힌 탭이면 사실대로 알린다.
function jumpToDeptSurface(socket: string, sid: number | null, label: string) {
  const out = switchToWorkspaceBySocket(socket);
  if (out === "missing") {
    toast("feed", "이동 불가", `${label} 탭이 이미 닫혔습니다 — 부서를 다시 열어 주세요.`);
    return;
  }
  if (out === "pending") {
    toast("feed", "부서 데몬 준비 중", `${label} 워크스페이스로 이동했습니다 — 기동이 끝나면 pane 이 나타납니다.`);
  } else if (sid != null) {
    jumpToSurface(sid, socket);
    const rt = panes.get(paneKey(sid, socket));
    if (rt) {
      rt.el.classList.add("inject-flash");
      setTimeout(() => rt.el.classList.remove("inject-flash"), 700);
    }
  }
  setCcOpen(false); // CC 패널이 pane 을 가리므로 닫는다
}

// ★0.14.44 C3 「정보성 알림 N건 모두 확인」 — 정보성 종류 ∧ 기다리는 연결 없음 ∧ 데몬이 올린 것 아님 만(판정 = feedclass.ts isBulkConfirmable). 소켓별 · 한 번에 최대 BULK_CONFIRM_MAX.
//   decision="dismissed"(판정 어휘 아님 — 거부 카운터 비오염). 순서대로 하나씩 보내고(동시 폭주 금지) 실패는 건수로 알린다.
function renderBulkConfirm(box: HTMLElement, items: FeedItem[], socket?: string) {
  const targets = items.filter((i) => isBulkConfirmable(i)).slice(0, BULK_CONFIRM_MAX);
  if (targets.length === 0) return;
  const row = document.createElement("div");
  row.className = "feed-bulk";
  const btn = document.createElement("button");
  btn.textContent = `정보성 알림 ${targets.length}건 모두 확인`;
  btn.title = BULK_CONFIRM_TITLE;
  const sum = document.createElement("span");
  sum.className = "fi-meta";
  sum.textContent = bulkConfirmSummary(targets);
  btn.addEventListener("click", async () => {
    btn.disabled = true;
    let failed = 0;
    try {
      for (const t of targets) {
        try {
          await invoke("feed_reply", { requestId: t.request_id, decision: "dismissed", socket });
        } catch {
          failed++;
        }
      }
    } finally {
      if (failed > 0) toast("health", "일부 알림을 확인하지 못했습니다", `${failed}건 — 이미 처리됐거나 부서 응답이 없습니다.`);
      btn.disabled = false;
      refreshFeed();
      refreshSidebarStatus();
    }
  });
  row.append(btn, sum);
  box.appendChild(row);
}

interface FeedSection {
  socket?: string;
  label: string;
  dept: string | null; // 등록부 키(본부 null) — 승인 카드의 부서 이름 확인에 쓴다
  ok: boolean;
  replyable: boolean;
  items: FeedItem[]; // 최신순
}

// 세대 가드(리뷰 1 의 4번) — 늦게 끝난 낡은 응답이 마지막 그림이 되지 않게 한다. 부서 묶음의 '더 보기' 펼침 상태(소켓 키)도 여기 둔다.
const feedDeptExpanded = new Set<string>();
const T_REPAIR_LIST = 2_000;
interface ApprovalLane { socket: string; dept: string; display_name?: string; replyable: boolean }
interface ApprovalScope { base_socket: string; known: boolean; lanes: ApprovalLane[]; revision?: string }
interface ApprovalRead { lane: unknown; requests: RepairCard[] }
interface ApprovalView {
  items: FeedItem[];
  deptSections: FeedSection[];
  repair: RepairBoard;
  legacyMode: boolean;
  baseUnreachable: boolean;
  registryUnknown: boolean;
}
let approvalScope: ApprovalScope | undefined;
let approvalRoster: ApprovalLane[] = [];
const confirmedApprovals = new Map<string | undefined, { value: ApprovalRead; readable: boolean; count: number }>();
const approvalFlights = new Map<string | undefined, { generation: number; request: Promise<ApprovalRead>; followUp: boolean }>();
const approvalRefresh = createApprovalRefresh(runApprovalRefresh);

function requestApprovalRefresh(includeBoard: boolean, supersede = false, followUp = false) {
  return approvalRefresh.request(includeBoard, supersede, followUp);
}

function invalidateApprovalRoster() {
  // Leave headquarters and ordinary Feed rows intact. Old card callbacks also
  // consult confirmedApprovals, including an already-open second confirmation.
  for (const key of confirmedApprovals.keys()) if (key !== undefined) confirmedApprovals.delete(key);
  document.getElementById("cc-feed-items")?.querySelectorAll?.("[data-department-card]").forEach(node => node.remove());
  pendingApprovals = [...pendingBySocket.values()].reduce((n, value) => n + value, confirmedApprovals.get(undefined)?.count ?? 0);
  updatePendingBadges(pendingApprovals);
}

function approvalRead(socket: string | undefined, generation: number, followUp: boolean) {
  const key = [...approvalFlights.keys()].find((active) => sameSocket(active, socket)) ?? socket;
  const existing = approvalFlights.get(key);
  if (existing) {
    if (!followUp) existing.followUp = true;
    return existing.generation === generation
      ? rpcT(existing.request, T_REPAIR_LIST).catch(() => undefined)
      : Promise.resolve(undefined);
  }
  const request = (invoke("repair_approval_list", { socket: socket ?? null }) as Promise<ApprovalRead>).then((value) => {
    if (!Array.isArray(value?.requests) || value.requests.some((card) => !card || typeof card.request_id !== "string" || typeof card.state !== "string")) {
      throw new Error("Invalid approval list");
    }
    return value;
  });
  const flight = { generation, request, followUp: false };
  approvalFlights.set(key, flight);
  const settled = () => {
    approvalFlights.delete(key);
    const survives = socket === undefined || !approvalScope?.known || approvalRoster.some((lane) => sameSocket(lane.socket, socket));
    if (flight.followUp && survives) void requestApprovalRefresh(ccOpen && ccTab === "feed", false, true).done;
  };
  void request.then(settled, settled);
  return rpcT(request, T_REPAIR_LIST).catch(() => { flight.followUp ||= !followUp; return undefined; });
}

function finishApprovalReads(generation: number, ordinary?: Map<string | undefined, number>) {
  if (!approvalRefresh.current(generation)) return;
  if (ordinary) {
    const sockets = workspaces.filter((w) => !w.seat && !w.pending && !w.deleting).map((w) => w.socket);
    const keyOf = (socket: string | undefined) =>
      socket === undefined || sameSocket(socket, approvalScope?.base_socket) ? DEFAULT_SOCKET_KEY : socket;
    const eligible = (key: string) => key === DEFAULT_SOCKET_KEY || (
      sockets.some((socket) => sameSocket(socket, key)) &&
      (!approvalScope?.known || approvalRoster.some((lane) => sameSocket(lane.socket, key)))
    );
    for (const key of pendingBySocket.keys()) if (!eligible(key)) pendingBySocket.delete(key);
    for (const [socket, value] of ordinary) if (eligible(keyOf(socket))) pendingBySocket.set(keyOf(socket), value);
  }
  const repairCount = [...confirmedApprovals.values()].reduce((n, { count }) => n + count, 0);
  pendingApprovals = [...pendingBySocket.values()].reduce((n, value) => n + value, repairCount);
  updatePendingBadges(pendingApprovals);
}

async function runApprovalRefresh({ generation, includeBoard, followUp }: {
  generation: number; includeBoard: boolean; followUp: boolean;
}) {
  const registrationNotice = IS_MACOS ? refreshApprovalRegistrationNotice(generation) : undefined;
  const includeFeed = includeBoard && ccOpen && ccTab === "feed";
  const feed = includeFeed ? rpcT(invoke("feed_list_all", { status: null }), T_LIST).catch((error: unknown) => {
    // Only a legacy host without the command needs this fallback. Never queue a second pooled read.
    if (!/unknown command|command .* not found/i.test(String(error)) || !claimFlight("approval:legacy-feed")) return null;
    const legacy = invoke("feed_list", { status: null });
    releaseFlightWhenSettled("approval:legacy-feed", legacy);
    return rpcT(legacy, T_REPAIR_LIST).then((value) => ({ legacy: value }), () => null);
  }) : Promise.resolve(null);
  const rawScope = await rpcT(invoke("approval_scope"), T_REG).catch(() => undefined) as ApprovalScope | undefined;
  if (!approvalRefresh.current(generation)) return;
  const known = rawScope?.known === true && typeof rawScope.base_socket === "string" && Array.isArray(rawScope.lanes) &&
    rawScope.lanes.every((row) => typeof row?.dept === "string" && typeof row.socket === "string" && !!row.socket);
  if (IS_MACOS && known && approvalScope && (rawScope.revision !== approvalScope.revision ||
      JSON.stringify(rawScope.lanes) !== JSON.stringify(approvalScope.lanes))) invalidateApprovalRoster();
  const roster = known ? rawScope!.lanes.filter((row, index, rows) => !sameSocket(row.socket, rawScope!.base_socket) &&
    rows.findIndex((other) => sameSocket(other.socket, row.socket)) === index) : approvalRoster;
  const results = await Promise.all([
    approvalRead(undefined, generation, followUp),
    ...roster.map((row) => known && row.replyable ? approvalRead(row.socket, generation, followUp) : undefined),
  ]);
  const received = await feed as { sockets?: { socket: string; dept: string | null; display_name?: string; ok: boolean; items?: FeedItem[]; replyable?: boolean }[];
    legacy?: { items?: FeedItem[] } } | null;
  if (!approvalRefresh.current(generation)) return;
  if (IS_MACOS && known && roster.length > 0) {
    const after = await rpcT(invoke("approval_scope"), T_REG).catch(() => undefined) as ApprovalScope | undefined;
    if (!approvalRefresh.current(generation)) return;
    if (!after?.known || !after.revision || after.revision !== rawScope.revision ||
        after.base_socket !== rawScope.base_socket || JSON.stringify(after.lanes) !== JSON.stringify(rawScope.lanes)) {
      invalidateApprovalRoster();
      if (!followUp) void requestApprovalRefresh(includeBoard, true, true).done;
      return;
    }
  }
  const baseSocket = typeof rawScope?.base_socket === "string" ? rawScope.base_socket : approvalScope?.base_socket ?? "";
  approvalScope = { base_socket: baseSocket, known, lanes: roster, revision: rawScope?.revision };
  approvalRoster = roster;
  if (known) {
    for (const key of confirmedApprovals.keys()) if (key !== undefined && !roster.some((row) => sameSocket(row.socket, key))) confirmedApprovals.delete(key);
    for (const key of pendingBySocket.keys()) if (key !== DEFAULT_SOCKET_KEY && !roster.some((row) => sameSocket(row.socket, key))) pendingBySocket.delete(key);
    for (const key of feedDeptExpanded) if (!roster.some((row) => sameSocket(row.socket, key))) feedDeptExpanded.delete(key);
  }
  const repair: RepairBoard = { cards: [], failed: [] };
  const names = new Map(roster.map((row) => [row.dept, ownerNamedDept(row.socket, row.display_name || row.dept)]));
  const now = Date.now();
  [undefined, ...roster.map((row) => row.socket)].forEach((socket, index) => {
    const row = roster[index - 1];
    const result = results[index];
    // Canonicalize stored keys as well as the roster on platforms with equivalent socket spellings.
    const previousKey = [...confirmedApprovals.keys()].find((key) => sameSocket(key, socket)) ?? socket;
    const previous = confirmedApprovals.get(previousKey);
    if (previousKey !== socket) confirmedApprovals.delete(previousKey);
    const value = result ?? previous?.value;
    const count = result ? new Set(result.requests.filter((card) => card.state === "pending" &&
      (card.expires_at === undefined || card.expires_at * 1000 > now)).map((card) => card.request_id)).size : previous?.count ?? 0;
    if (value) confirmedApprovals.set(socket, { value, readable: result !== undefined, count });
    const label = row ? names.get(row.dept)! : "본부";
    if (!result) repair.failed.push({ label, error: "현재 목록을 확인할 수 없습니다" });
    if (!value) return;
    const seen = new Set<string>();
    for (const card of value.requests) {
      if (seen.has(card.request_id)) continue;
      seen.add(card.request_id);
      repair.cards.push({ card, socket, name: label,
        dept: repairDeptLine([{ label, dept: row?.dept ?? null }], value.lane, names),
        readOnly: !result || (IS_MACOS && socket !== undefined && !card.binding) });
    }
  });
  finishApprovalReads(generation);
  if (!(includeFeed && ccOpen && ccTab === "feed")) {
    await registrationNotice;
    return;
  }
  const ordinaryRows = Array.isArray(received?.sockets) ? received.sockets.filter((row) => row && typeof row.socket === "string") : [];
  const baseRow = ordinaryRows.find((row) => row.dept === null);
  const deptSections = known ? roster.map((lane) => {
    const row = ordinaryRows.find((row) => row.dept === lane.dept && sameSocket(row.socket, lane.socket));
    const items = row?.ok && Array.isArray(row.items) ? row.items : [];
    return { socket: lane.socket, dept: lane.dept, label: names.get(lane.dept)!, items,
      ok: row?.ok === true, replyable: row?.replyable === true && lane.replyable };
  }) : [];
  const legacyItems = Array.isArray(received?.legacy?.items) ? received.legacy.items : [];
  renderApprovalFeed({ items: (baseRow?.ok && Array.isArray(baseRow.items) ? baseRow.items : legacyItems).slice().reverse(),
    deptSections, repair, legacyMode: !!received?.legacy, baseUnreachable: !baseRow?.ok && !received?.legacy, registryUnknown: !known });
  await registrationNotice;
}

async function refreshApprovalRegistrationNotice(generation: number) {
  const notice = await rpcT(invoke("repair_registration_notice"), T_REPAIR_LIST).catch(() => undefined) as
    { labels: string[]; unknown: boolean } | undefined;
  if (!notice || !Array.isArray(notice.labels) || !approvalRefresh.current(generation)) return;
  const labels = notice.labels.map((label) => `미확인 부서 후보 ${label}`);
  const message = labels.length
    ? `${labels.join(", ")}의 승인 요청은 부서 등록이 확인될 때까지 열거나 응답할 수 없습니다.`
    : notice.unknown ? "부서 등록을 확인할 수 없어 일부 승인 요청이 보이지 않을 수 있습니다." : "";
  const indicator = document.getElementById("cc-approval-availability");
  if (indicator) {
    indicator.hidden = !message;
    indicator.textContent = labels[0] ? `승인 확인 필요 · ${labels[0]}${labels.length > 1 ? " 외" : ""}` : message ? "승인 확인 필요" : "";
    indicator.title = message;
  }
  const feed = document.getElementById("cc-feed-availability");
  if (feed) {
    feed.hidden = !message;
    feed.textContent = message ? `${message} 관리 경로에서 부서 등록을 확인한 뒤 승인 Feed를 다시 여세요. 요청이 만료됐다면 담당 워커에게 재제출을 요청하세요.` : "";
  }
  const actions = document.getElementById("cc-registration-actions");
  if (!actions) return;
  actions.hidden = !message;
  actions.replaceChildren();
  if (!message) return;
  for (const name of notice.labels) {
    const button = document.createElement("button");
    button.textContent = `부서 등록 관리 · ${name}`;
    button.onclick = async () => {
      button.disabled = true;
      try { await manageRegistration(name); } finally { button.disabled = false; }
    };
    actions.appendChild(button);
  }
  const retry = document.createElement("button");
  retry.textContent = "등록 다시 확인";
  retry.onclick = () => void refreshFeed(false, true);
  actions.appendChild(retry);
}

async function manageRegistration(name: string) {
  if (!IS_MACOS) return;
  try {
    const preview = await invoke("review_department_registration", { name }) as
      { revision: string; display: string; account: string; workspace: string };
    if (!preview?.revision || !preview.display || !preview.account || !preview.workspace) throw Error("unavailable");
    const details = [`${preview.display} (${name})`, `작업 폴더 · ${preview.workspace}`, `계정 · ${preview.account}`,
      "실행 중인 이 부서의 등록만 복구합니다. 승인 요청에는 응답하지 않습니다."];
    if (!await confirmModal("부서 등록을 복구할까요?", details.join("\n"))) return;
    const done = await invoke("review_department_registration", { name, expected: preview.revision }) as { restored: boolean };
    if (done?.restored !== true) throw Error("unavailable");
    toast("feed", "부서 등록을 복구했습니다", "현재 승인 요청을 다시 확인합니다.");
  } catch (error) {
    if (String(error) === "busy") toast("feed", "부서 등록부를 다른 작업이 쓰고 있습니다.", "바뀐 것은 없습니다. 잠시 뒤 다시 누르세요.");
    else toast("feed", String(error) === "removed" ? "삭제한 부서는 복구하지 않습니다." : "부서 등록을 확인할 수 없습니다.",
      "부서 관리에서 이력을 확인한 뒤 다시 시도하세요.");
  }
  invalidateApprovalRoster();
  await refreshFeed(false, true);
}

/** 「스스로 해결」(T5b): 카드의 결정 — `approve` 는 데몬이 도우미(운영체제 본인 확인)를 **시작만** 하고 곧바로 돌아온다(결과는 사건으로 온다 · 기다리지 않는다).
 *  `socket` 은 그 카드가 **온 곳**이다(누를 때의 창이 아니다) — 없으면 본부. */
async function decideRepair(requestId: string, decision: "approve" | "reject", socket: string | undefined, binding?: string): Promise<void> {
  try {
    await invoke("repair_approval_decide", { requestId, decision, socket: socket ?? null, ...(IS_MACOS && socket ? { binding } : {}) });
    if (decision === "approve") daemonToast("feed", "본인 확인 창을 띄웠습니다", "운영체제 창에서 Touch ID 또는 로그인 암호로 확인하세요.");
  } catch (e) {
    const reason = e instanceof Error ? e.message : String(e);
    if (reason.startsWith("socket_not_allowed:")) {
      toast("feed", "부서의 승인 연결을 확인할 수 없어 요청에 응답하지 않았습니다.", "");
    } else if (reason.startsWith("registry_unavailable:")) {
      toast("feed", "부서 등록을 확인할 수 없어 승인 요청에 응답하지 않았습니다.", "");
    } else {
      daemonToast("feed", "수리 승인 요청을 처리하지 못했습니다", String(e));
    }
  }
  refreshFeed();
}

async function refreshFeed(followUp = false, supersede = false) {
  if (!(ccOpen && ccTab === "feed")) return;
  await requestApprovalRefresh(true, supersede, followUp).done;
}

function renderApprovalFeed({ items, deptSections, repair, legacyMode, baseUnreachable, registryUnknown }: ApprovalView) {
  const box = document.getElementById("cc-feed-items")!;
  box.innerHTML = "";
  if (registryUnknown) box.appendChild(repairUnreadableLine(document, { label: "부서 등록부", error: "현재 확인할 수 없습니다" }));
  if (baseUnreachable) {
    const note = document.createElement("div");
    note.className = "cc-empty";
    note.textContent = "본부는 지금 응답이 없습니다 — 자동으로 다시 확인합니다";
    box.appendChild(note);
  }
  for (const shownCard of repair.cards) {
    // 카드 하나씩 가둔다 — 한 부서의 이상한 카드가 이 목록 전체를 비우지 않는다.
    try {
      const node = buildRepairCard(document, shownCard.card, Date.now(), (rid, d) => void decideRepair(rid, d, shownCard.socket, shownCard.card.binding), {
          dept: shownCard.dept, clock: Date.now, onExpired: () => void refreshFeed(),
          readOnly: shownCard.readOnly,
          openDepartment: IS_MACOS && shownCard.socket && !shownCard.readOnly ? () => {
            const status = switchToWorkspaceBySocket(shownCard.socket!);
            toast("feed", status === "missing" ? "부서 창이 열려 있지 않습니다." : "담당 워커에게 재제출을 요청하세요.",
              `${shownCard.name} · ${shownCard.card.repair} · ${shownCard.card.request_id}`);
          } : undefined,
          stillPending: () => {
            const latest = confirmedApprovals.get(shownCard.socket);
            return latest?.readable === true && latest.value.requests.some((card) =>
              (!IS_MACOS || shownCard.socket === undefined || (!!card.binding && card.binding === shownCard.card.binding)) &&
              card.request_id === shownCard.card.request_id && card.state === "pending" &&
              (card.expires_at === undefined || card.expires_at * 1000 > Date.now()));
          },
        });
      if (IS_MACOS && shownCard.socket) node.dataset.departmentCard = "true";
      box.appendChild(node);
    } catch (e) {
      repair.failed.push({ label: shownCard.name ?? "이 창", error: `카드를 그리지 못했습니다: ${String(e)}` });
    }
  }
  for (const f of repair.failed) box.appendChild(repairUnreadableLine(document, f));
  if (!registryUnknown && !baseUnreachable && items.length === 0 && repair.cards.length === 0 && repair.failed.length === 0 && !(deptSections.some((d) => d.items.length > 0 || !d.ok))) {
    // ★'비어 있음'만 적으면 거짓말이 될 수 있다 — 이 목록은 기본 데몬 1개만 보므로 부서 데몬에
    //  대기가 남아 있어도 비기 때문이다. 그 경우 사유를 함께 적는다.
    //  ※ 수치는 **타 소켓 직접 합**(pendingBySocket 소켓별 값)이다 — 전 소켓 합산(pendingApprovals)을
    //    쓰면 기본 데몬 자신의 대기까지 '다른 워크스페이스'로 오안내한다(두 조회 사이 스큐).
    //  ★#4-b: 종전엔 여기서도 문장 한 줄로 끝나 '어느 부서'가 없었다 — 부서별 행+이동 버튼을
    //    그린다(빈 목록일 때야말로 오너가 '멈췄다'고 오해하는 화면이다).
    if (deptPendingRows().length === 0) {
      box.textContent = "(비어 있음)";
      return;
    }
    const empty = document.createElement("div");
    empty.className = "cc-empty";
    empty.textContent = "(기본 데몬에는 항목이 없습니다)";
    box.appendChild(empty);
    renderOtherWorkspacePending(box);
    return;
  }
  // ★대기 항목을 **먼저·많이** 렌더한다. 종전엔 최신순 50건만 잘랐는데, 데몬의 보존 한도가
  //  "pending 전부 + 종결 최근 1000건"(state.rs 의 FEED_RETAIN)이라 **오래된 pending 은 종결
  //  항목 더미에 밀려 화면에 안 나온다**. 그런데 대기 배지(refreshSidebarStatus)는 데몬 집계라
  //  그 항목까지 세므로 "배지에는 있는데 목록에는 없어 치울 수 없는" pending 이 생긴다 —
  //  아래 '알림 치우기'가 닿지 못하는 사각이다. ∴ pending 을 앞에 놓고 남는 자리만 종결로 채운다.
  //
  // ★상한을 둔다(PENDING_RENDER_CAP) — 종전의 '전건 렌더'는 무상한이었고 그것은 위험했다:
  //  pending 은 상한이 없는 집합이고(FEED_RETAIN 은 종결 항목에만 적용), 승인 프롬프트를 띄운
  //  채 pane 이 죽으면 stale-clear 가 종료 surface 를 건너뛰어(governance.rs) 그 항목은 영구
  //  잔존한다. refreshFeed 는 모든 feed.* 이벤트마다 돌므로 N 건을 하나씩 치우면 O(N²) DOM
  //  재구성이 된다 — 앵커 ④(전 pane 사망) 시나리오에서 UI 가 함께 굳는다.
  //  ※ 같은 라운드에 상수배도 줄였다: 치우기 핸들러의 finally 에 있던 refreshFeed 를 없애
  //    이벤트 구동 1회로 합쳤다(종전엔 클릭 1회당 2회 재렌더 — 아래 dismiss 주석 참조).
  //  상한을 두되 '지울 수 없는 pending 은 없어야 한다'는 목표는 아래 '나머지 보기'로 유지한다.
  //
  // ★스코프 정직 고지(종전 주석은 여기서 **거짓**이었다 — 적대검증 2R major):
  //  이 목록·치우기는 **기본 데몬 1개**만 본다(feed_list·feed_reply 둘 다 default_socket 고정).
  //  반면 대기 배지는 전 워크스페이스 소켓의 org_status.feed.pending 합산이다. ∴ 부서 데몬의
  //  pending 은 지금도 '배지에는 있으나 이 목록에 없는' 상태로 남는다 — 종전 주석의
  //  "절대 조건: GUI 에서 지울 수 없는 pending 은 없어야 한다(달성)" 은 기본 데몬 한정으로만
  //  참이었다. 그 차이를 숨기지 않고 아래 배너로 표시한다(사각을 아는 것이 사각을 없애기 전의
  //  최소 의무다). 근본 수리는 feed_list/feed_reply 의 소켓 인지화이며 이번 릴리스 범위 밖이다.
  const PENDING_RENDER_CAP = 200;
  const pendingItems = items.filter((i) => i.status === "pending");
  const settledItems = items.filter((i) => i.status !== "pending");
  const pendingShown = feedPendingExpanded ? pendingItems : pendingItems.slice(0, PENDING_RENDER_CAP);
  const pendingHidden = pendingItems.length - pendingShown.length;
  const shown = pendingShown.concat(settledItems.slice(0, Math.max(0, 50 - pendingShown.length)));

  // (a) 이 목록이 닿지 못하는 대기(=부서 데몬 등 타 소켓)를 명시한다.
  //     ★값의 출처(2026-08-17 교체 — 성찰3 설계렌즈 minor): 종전에는
  //     `pendingApprovals - pendingItems.length` 라는 **스코프가 다른 두 값의 뺄셈**이었다.
  //     피감수는 이 목록(기본 데몬 feed_list)의 pending 수, 감수는 전 소켓 합산이라
  //     ⓐ부서 데몬 하나가 일시 미응답이면(refreshSidebarStatus 의 catch 가 0으로 접는다)
  //       결과가 과소·음수가 되어 배너가 사라지고, ⓑ두 조회 사이 스큐로는 과대가 되어
  //       "다른 워크스페이스에 N건" 이 사실이 아닌 수를 단정했다.
  //     이제 refreshSidebarStatus 가 같은 순회에서 소켓별로 보관한 값을 직접 합산한다
  //     (deptPendingRows = 기본 소켓을 뺀 부서별 행, 그 합이 총계) — 뺄셈이 없으니 음수가
  //     불가능하고, 이 목록의 길이·갱신 시점과 무관하다.
  //     ★#4-b(2026-08-22): 그 값을 문장 한 줄로만 쓰던 것을 **부서별 행 + 이동 버튼**으로 바꾼다.
  //     "N건이 어딘가에 있다"는 고지는 사각을 아는 데까지만 데려다줄 뿐, 오너를 그 부서로
  //     데려가지 못했다(그래서 부서 상태가 '멈춤'으로 체감됐다).
  if (legacyMode) renderOtherWorkspacePending(box); // 종전 경로(feed_list_all 을 쓸 수 없을 때)의 대비 — 새 경로에서는 부서가 아래에 같은 목록으로 나온다(C2)
  else if (deptSections.length > 0) {
    const hh = document.createElement("div");
    hh.className = "feed-dept-head";
    hh.textContent = `본부 — 대기 ${pendingItems.length}건`;
    box.appendChild(hh);
  }
  // ★0.14.44 C3 「정보성 알림 N건 모두 확인」 — 이 소켓(본부)의 목록 위에.
  renderBulkConfirm(box, pendingItems);
  // (b) 상한 초과분은 '나머지 보기'로 연다 — 지울 수 없는 pending 을 만들지 않기 위함이다.
  if (pendingHidden > 0) {
    const more = document.createElement("button");
    more.textContent = `대기 ${pendingHidden}건 더 보기 (총 ${pendingItems.length}건)`;
    more.title = "대량 렌더는 UI 를 느리게 만들 수 있습니다 — 필요할 때만 펼치세요.";
    more.addEventListener("click", () => {
      feedPendingExpanded = true;
      refreshFeed();
    });
    box.appendChild(more);
  }
  const headOrigin: FeedOrigin = { label: "본부", replyable: true };
  const renderItem = (item: FeedItem, origin: FeedOrigin) => {
    const sock = origin.socket; // 없으면 본부(종전) · 있으면 그 부서 소켓 — 응답·치우기에 그대로 쓴다(열쇠 = (소켓, request_id))
    const el = document.createElement("div");
    el.className = `feed-item ${item.status}`;
    const title = document.createElement("div");
    title.className = "fi-title";
    title.textContent = item.title;
    const meta = document.createElement("div");
    meta.className = "fi-meta";
    meta.textContent = `${item.kind} · ${item.request_id}` + (item.surface_id != null ? ` · surface:${item.surface_id}` : "");
    const body = document.createElement("div");
    body.className = "fi-body";
    body.textContent = item.body;
    el.append(title, meta, body);
    // ★데몬이 화면 패턴으로 감지해 올린 승인 항목은 Allow/Deny가 **아무 효과도 내지 못한다**(W-4).
    //  근거(코드 실측):
    //   ① 발행 경로는 governance.rs 의 check_approvals — 그 함수 doc이 "★자동 응답 절대 금지 —
    //      감지·격상만"이라고 못박고 있고, 발행에 쓰는 Daemon::push_feed_notification(state.rs)은
    //      **waiter를 등록하지 않는다**(feed.push의 wait 경로와 달리 oneshot 채널이 없다).
    //   ② feed.reply 핸들러(handlers.rs)는 항목을 resolved로 바꾸고 대기자를 깨우고 감사에 남길
    //      뿐, PTY에는 **한 바이트도 쓰지 않는다**(그 핸들러 전체에 WriteReq·try_write 사용 0건).
    //  ∴ 버튼을 눌러도 앱의 프롬프트는 그대로 남고 목록에서 항목만 사라진다 = 사용자를 속이는
    //  버튼이다. 실제 응답은 그 pane에서 사람이 직접 해야 하므로 '점프' 버튼으로 대체한다.
    //
    //  ★판별 기준은 isDaemonDetectedApproval(위 FeedItem 선언 옆)에 단일화돼 있다 — 커맨드
    //  팔레트의 'feed 승인' 액션이 **같은 술어**로 이 부류를 제외해야 하기 때문이다(팔레트가
    //  여기서 없앤 기만 버튼을 되살리던 결함의 수리 · 적대검증 2R). 근거·위조 불가 논증은
    //  그 함수 주석에 있다.
    //
    //  ★그러나 **수동 해소 경로는 반드시 남긴다**(적대검증 지적 반영 — 초판은 '점프'만 두어
    //  치우기를 없앴고 그것은 지울 수 없는 항목을 만들었다). 초판 주석은 "항목 정리는 데몬이
    //  한다(stale-clear)"고 적었는데 그 서술은 **불완전**하다:
    //   · stale-clear 를 도는 루프(governance.rs check_approvals)는 surface 목록을 돌면서
    //     `if s.exited { continue; }` 로 **종료된 surface 를 건너뛴다** → 그 surface 의 pending
    //     감지 항목은 stale-clear 를 영원히 못 받는다.
    //   · surface 종료·삭제 시 feed 항목을 해소하는 훅도 없다(resolve_feed_item 호출처는
    //     feed.reply 핸들러 · 채널 응답 · 위 stale-clear 셋뿐 — exit 훅 0건).
    //  ∴ 승인 프롬프트를 띄운 채 pane 이 죽으면 그 항목은 자동으로도 수동으로도 사라지지 않아
    //  대기 배지를 영구 오염시킨다. 그래서 '치우기'를 항상 제공한다.
    //
    //  ★두 버튼의 의미를 분리해 사용자를 속이지 않는다(이 수리의 원래 목적 보존):
    //   · '이 pane에서 직접 응답' = 점프만. 실제 응답은 사람이 그 pane 에서 한다.
    //   · '알림 치우기' = **목록 정리 전용**. feed_reply 로 항목만 resolved 로 바꾼다 — 앱의
    //     프롬프트에는 한 바이트도 가지 않는다(그 사실을 버튼 라벨·note·title 에 명시).
    //  ★decision="dismissed" 인 이유: "deny" 를 쓰면 데몬의 거부 카운터(record_approval_deny —
    //   approve_auto_route ON 일 때 back-pressure 집계)에 잡혀 '거부가 쌓였다'는 **거짓 신호**가
    //   된다. 그 카운터는 deny|no|reject 만 세므로 별도 어휘를 쓰면 집계에 오염이 없고, 해소된
    //   항목에는 `→ dismissed` 로 표시돼(아래 fi-decision 분기) 감사에서도 '앱 응답'과 구분된다.
    //   decision 문자열은 데몬이 검증하지 않는다 — feed.reply 핸들러는 param_str 로 받아
    //   resolve_feed_item_audited 에 그대로 넘길 뿐 어휘 화이트리스트가 없다(handlers.rs).
    //  ★자기승인 가드(§3.2)에 걸리지 않는 근거는 **두 겹**이다(둘 중 하나만으로도 충분):
    //   ① is_self_approval 은 `decision != "allow"` 면 즉시 false 다(state.rs 첫 줄 분기) —
    //     "dismissed" 는 어떤 발행자 조합에서도 가드에 닿지 않는다.
    //   ② 데몬 발행 항목은 publisher_pid·publisher_pgid·publisher_surface 가 **모두 None** 이라
    //     (state.rs push_feed_notification) pid/pgid 일치·surface 분기 세 갈래가 전부 불성립이다.
    //     ※ publisher_surface 까지 None 인 것이 중요하다 — Some 이면 surface 미귀속 호출자
    //       (GUI)는 fail-closed 로 차단되므로 ②만으로는 안전하지 않았을 것이다.
    const daemonDetected = isDaemonDetectedApproval(item);
    if (item.status === "pending" && daemonDetected) {
      const note = document.createElement("div");
      note.className = "fi-meta";
      // ★'치우기'의 데몬측 부작용을 숨기지 않는다(적대검증 2R minor). "앱에는 아무것도 전달되지
      //  않습니다"는 참이지만 '아무 일도 일어나지 않는다'로 읽힌다 — 실제로는 두 가지가 일어난다:
      //   ① 화면에 승인 프롬프트가 **아직 살아 있으면** 데몬의 재발행 억제(L3 코얼레싱 가드
      //      has_pending_daemon_approval)가 풀려, (surface,pattern) 60초 debounce 뒤 같은
      //      에피소드가 다시 올라온다(≤60초 내 재출현 + 토스트·OS 배너 재발화). 정상 동작이다.
      //   ② 새 항목은 created_at 이 갱신되므로 '사람 개입 필요' 격상(approval.stalled)의
      //      방치 시계가 그때마다 처음부터 다시 간다.
      //  ∴ 치우기는 '이미 사람이 응답했거나 pane 이 죽은' 항목에 쓰는 정리 버튼이다.
      note.textContent =
        "데몬이 화면에서 감지한 승인 대기입니다 — 여기서 승인/거부해도 앱에는 전달되지 않습니다. 해당 pane에서 직접 응답하세요. " +
        "('알림 치우기'는 이 목록에서만 지웁니다. 그 pane에 승인 프롬프트가 아직 떠 있으면 데몬이 잠시 뒤 다시 감지해 항목이 재등장할 수 있고, 치울 때마다 방치 경보 대기시간이 다시 시작됩니다.)";
      const actions = document.createElement("div");
      actions.className = "fi-actions";
      const jump = document.createElement("button");
      jump.textContent = sock ? "그 화면으로 이동" : "이 pane에서 직접 응답";
      const target = item.surface_id;
      if (target == null) {
        // surface 미상(구 영속 라인 등) — 점프 대상이 없으면 비활성해 헛클릭을 막는다.
        // ★이때도 아래 '치우기'는 살아 있다 — 그것이 이 항목에 남는 유일한 동작이다(무동작 금지).
        jump.disabled = true;
        jump.title = "대상 surface 미상 — 해당 pane을 직접 찾아 응답하세요";
      } else {
        jump.addEventListener("click", () => {
          if (sock) {
            jumpToDeptSurface(sock, target, origin.label); // ★0.14.44 C2 — 부서 워크스페이스로 바꾸고 그 좌석을 띄워 잠깐 강조
            return;
          }
          // 본부 항목 — socket 미지정 = 기본 데몬 ws(종전).
          jumpToSurface(target);
          setCcOpen(false); // CC 패널이 pane을 가리므로 닫는다 — 프롬프트를 바로 보고 답하게.
        });
      }
      const dismiss = document.createElement("button");
      dismiss.textContent = "알림 치우기";
      dismiss.title =
        "이 알림 항목만 목록에서 지웁니다 — 앱에는 아무것도 전달되지 않습니다(pane 종료 등으로 데몬 자동 정리가 닿지 않는 항목의 수동 해소 경로).\n" +
        "⚠ 해당 pane에 승인 프롬프트가 아직 떠 있으면 데몬이 잠시 뒤(최대 1분) 다시 감지해 항목이 재등장합니다 — 정상 동작입니다.\n" +
        "⚠ 치울 때마다 '사람 개입 필요' 방치 경보(approval.stalled)의 대기시간이 처음부터 다시 시작됩니다.";
      wireFeedDismiss(dismiss, item.request_id, sock); // 클릭 배선 = 공용 헬퍼(주석·근거는 그쪽)
      actions.append(jump, dismiss);
      el.append(note, actions);
    } else if (item.status === "pending" && classifyPendingFeed(item) === "cycle-verify") {
      // ★[W4-B · 결함 7] cycle-verify 는 GUI 에서 판정할 수 없다 — Allow/Deny 를 내린다
      //  (W-4 기만 버튼 재도입 금지). 근거·분류 우선순위는 feedclass.ts(classifyPendingFeed)
      //  주석 참조: GUI Allow 는 operator 토큰 경로(pane 미귀속·resolver_surface=None)라
      //  cycle-agent 의 영수증 검증(cys.rs cycle_receipt_ok — resolver==지정 검증자 대조)이
      //  거부한다 — 항목만 소모되고 clear 는 실행되지 않으며, 검증자의 정상 reply 기회도
      //  사라진다. ∴ '지정 검증자 pane 에서만 판정 가능' 안내 + 목록 정리 전용 치우기만
      //  남긴다(무동작 pending 금지 — daemon-detected 부류와 동일 처방).
      //  ※ 점프 버튼은 두지 않는다: item.surface_id 는 **cycle 대상** surface 지 판정
      //  주체(지정 검증자 pane)가 아니다 — 거기로 점프시키면 또 다른 오도가 된다.
      const note = document.createElement("div");
      note.className = "fi-meta";
      note.textContent = CYCLE_VERIFY_NOTE;
      const actions = document.createElement("div");
      actions.className = "fi-actions";
      const dismiss = document.createElement("button");
      dismiss.textContent = "알림 치우기";
      dismiss.title = CYCLE_VERIFY_DISMISS_TITLE;
      wireFeedDismiss(dismiss, item.request_id, sock);
      actions.append(dismiss);
      el.append(note, actions);
    } else if (item.status === "pending" && sock && isHeadOnlyProcedureKind(item.kind)) {
      // ★0.14.44 C2 — 본부 전용 절차가 붙은 두 종류(팀 만들기 제안 · CEO 승격 요청)가 부서 소켓에서 보이면 Allow 를 두지 않고 「그 부서로 이동」만.
      const note = document.createElement("div");
      note.className = "fi-meta";
      note.textContent = "본부에서만 처리하는 종류의 요청이 이 부서에 올라와 있습니다 — 해당 부서로 이동해 확인하세요.";
      const actions = document.createElement("div");
      actions.className = "fi-actions";
      const go = document.createElement("button");
      go.textContent = "그 부서로 이동";
      go.addEventListener("click", () => jumpToDeptSurface(sock, null, origin.label));
      actions.append(go);
      el.append(note, actions);
    } else if (item.status === "pending" && sock && !origin.replyable) {
      // 이 앱이 응답을 보낼 수 없는 소켓(부서 등록부에 없음 · 토큰 폴더가 본부와 같음) — 단추를 내리고 이동만(백엔드도 거부한다).
      const note = document.createElement("div");
      note.className = "fi-meta";
      note.textContent = "이 부서의 항목은 앱에서 처리할 수 없습니다 — 해당 부서로 이동해 그 pane 에서 처리하세요.";
      const actions = document.createElement("div");
      actions.className = "fi-actions";
      const go = document.createElement("button");
      go.textContent = "그 부서로 이동";
      go.addEventListener("click", () => jumpToDeptSurface(sock, item.surface_id ?? null, origin.label));
      actions.append(go);
      el.append(note, actions);
    } else if (item.status === "pending" && classifyPendingFeed(item) === "team-create") {
      // ★U16(0.14.41) 팀 만들기 제안 카드 — 일반 Allow/Deny 를 두지 않는다(Allow 는 팀을 만들지 않고
      //  항목만 소각하는 기만 버튼이 된다 · 근거는 feedclass.ts). [확인 창 열기] → 확인 창 [만들기] 만이
      //  생성 경로이고, 거부는 이 카드의 [만들지 않기] 하나다(확인 창의 '나중에'는 거부가 아니다).
      //  본문은 JSON 원문 대신 이름·하는 일 원문을 그대로 보인다.
      // ★R10(2026-09-23): 안내문은 대화 승인 경로(오너가 대화에서 '만들어' → 훅이 발급한 1회용 토큰으로 master 가
      //  집행)를 먼저 적고, 이 카드는 화면 경로로 남는다 — 카드의 버튼·생성 경로·거부 경로는 그대로다.
      // ★(0.14.42 리뷰 m6) 대화 경로는 **대표가 먼저 질문(ask)을 연 경우에만** 열린다. 이미 CEO 로 승격된 기계는
      //  MASTER_DIRECTIVE 가 사용자 소유라 신본 지침이 .new 로만 도착해(pack-merge 전) 대표가 묻지 않는다 — 그래서
      //  '대표가 여쭈면'을 조건으로 적는다(무조건 "말씀하시면 바로 만듭니다"는 그 기계에서 거짓).
      const parsed = parseTeamProposal(item);
      if (parsed.ok) body.textContent = teamCardText(parsed.spec);
      const note = document.createElement("div");
      note.className = "fi-meta";
      note.textContent = parsed.ok
        ? "본부 대표가 제안한 새 팀입니다 — 대표가 대화에서 '만들까요?'라고 여쭈면 '만들어'라고 답해 주시면 바로 만듭니다. 화면에서 직접 하시려면 [확인 창 열기] → [만들기]."
        : `제안 형식 오류(${parsed.reason}) — 만들 수 없습니다. [만들지 않기]로 정리하세요.`;
      const actions = document.createElement("div");
      actions.className = "fi-actions";
      const openBtn = document.createElement("button");
      openBtn.className = "allow";
      openBtn.textContent = "확인 창 열기";
      openBtn.disabled = !parsed.ok;
      openBtn.addEventListener("click", () => {
        // ★(2026-09-23 §5-4) 무음 경로 0 — 종전 `void` 는 흐름의 예상 밖 예외(거부된 약속)를 삼켜, 누른 결과가
        //   화면에 아무것도 남지 않을 수 있었다. 정상 분기는 흐름 안에서 저마다 가시 효과를 낸다.
        runTeamProposalFlow(item).catch((e) =>
          toast("health", "팀 만들기 확인 창을 열지 못했습니다 — 제안은 그대로 남아 있습니다", String(e)),
        );
      });
      const noBtn = document.createElement("button");
      noBtn.className = "deny";
      noBtn.textContent = "만들지 않기";
      noBtn.addEventListener("click", async () => {
        noBtn.disabled = true;
        openBtn.disabled = true;
        try {
          await invoke("feed_reply", { requestId: item.request_id, decision: "deny" });
          toast("feed", "팀 만들기 제안을 닫았습니다", item.title);
        } catch (e) {
          toast("health", "제안 닫기 실패", feedReplyErrorText(e));
        } finally {
          refreshFeed();
          refreshSidebarStatus();
        }
      });
      actions.append(openBtn, noBtn);
      el.append(note, actions);
    } else if (item.status === "pending" && classifyPendingFeed(item) === "owner-need") {
      // ★0.15.4 item 3 — "오너가 필요합니다": 대표가 오너의 결정을 기다리는 기록. 읽기 전용 카드다(컷 R1): 일반 Allow/Deny 를 두지 않고(아무것도 승인하지
      //  않는 기만 버튼 · 근거는 feedclass.ts) 오너 이름으로 닫는 단추도 없다. 오너는 대화에서 대표에게 답하고, 닫는 것은 연 대표 자리뿐이다
      //  (`cys owner-need close <id> --answered|--withdrawn` — 데몬이 연 자리의 역할로만 받는다).
      const need = parseOwnerNeedBody(item.body);
      body.textContent = need ? need.line : item.title;
      const note = document.createElement("div");
      note.className = "fi-meta";
      note.textContent = need
        ? `${need.role === "master" ? "대표" : need.role}가 오너의 결정을 기다립니다 — 대화에서 대표에게 답해 주세요. 답이 오면 대표가 이 기록을 닫습니다.`
        : "대표가 오너의 결정을 기다립니다(기록 형식을 읽지 못해 제목을 그대로 보입니다) — 대화에서 대표에게 답해 주세요.";
      el.append(note);
    } else if (item.status === "pending" && classifyPendingFeed(item) === "usage-ask") {
      // Row 82: may the renewal of the rules use his Claude login? The words are the daemon's; his answer goes to the daemon that asked.
      el.append(
        usageAskActions(document, el, async (decision) => {
          try {
            await invoke("feed_reply", { requestId: item.request_id, decision, socket: sock });
          } catch (e) {
            toast("health", "답을 전하지 못했습니다. 다시 눌러 주세요.", feedReplyErrorText(e));
          } finally {
            refreshFeed();
            refreshSidebarStatus();
          }
        }),
      );
    } else if (item.status === "pending" && isConfirmableNotice(item)) {
      // ★0.14.44 C3 — 정보성 알림(기다리는 연결 없음)에는 Allow·Deny 대신 「확인」 하나(`dismissed`) — 알림에 승인 단추가 달려 있으면 초보가 무엇을 승인하는지 알 수 없다.
      //   기다리는 연결이 있으면(waiter=true) 이 분기를 타지 않고 종전 단추를 그대로 둔다(「확인」의 응답은 기다리는 쪽에 거부로 가기 때문 — 마지막 확인 D2).
      const actions = document.createElement("div");
      actions.className = "fi-actions";
      const ok = document.createElement("button");
      ok.textContent = NOTICE_CONFIRM_LABEL;
      ok.title = "이 알림을 확인했습니다 — 목록에서 닫습니다(승인이 아닙니다).";
      wireFeedDismiss(ok, item.request_id, sock);
      actions.append(ok);
      el.append(actions);
    } else if (item.status === "pending") {
      const actions = document.createElement("div");
      actions.className = "fi-actions";
      const btns: HTMLButtonElement[] = [];
      for (const [label, decision, cls] of [["Allow", "allow", "allow"], ["Deny", "deny", "deny"]] as const) {
        const btn = document.createElement("button");
        btn.className = cls;
        btn.textContent = label;
        btn.addEventListener("click", async () => {
          // ★GUI 오퍼레이터 승인(오너 2026-07-15 · 리뷰어1 R1 반영): in-flight 동안 두 버튼 비활성
          // (이중클릭·상반 결정 경합 차단), finally에서 전 경로(성공 포함) 재활성 후 재렌더로 일원화
          // — 기존 .catch(() => {}) 은폐 제거 + 실패 시 사유 토스트.
          btns.forEach((b) => (b.disabled = true));
          try {
            // ★CEO 승격 Allow 결함 수리(오너 2026-07-15 + 적대검증 D-2/3/4): 이 요청을 만든 cys-dept
            // 대기자는 데몬 재시작 등으로 죽어 pending 고아가 되며, feed_reply만으론 승격이 집행되지
            // 않았다(먹통). ①머신 kind(ceo-promote-request)로만 라우팅 — 제목 정규식은 정보성 알림
            // ("보류/대기")에도 매칭돼 오탐(D-3). ②승격을 feed_reply보다 **먼저** 집행 — 실패 시 항목을
            // pending으로 남겨 재시도 가능(D-4). ③promote-ceo가 미승격 PENDING이면 exit 5→Err→실패
            // 표시(가짜 "완료" 토스트 차단·D-2).
            const isCeoPromote = item.kind === "ceo-promote-request";
            if (isCeoPromote && decision === "allow") {
              try {
                const r = (await invoke("approve_ceo_promotion")) as string;
                try {
                  await invoke("feed_reply", { requestId: item.request_id, decision });
                  toast("watchdog", "✅ CEO 승격 완료", r || "기본 데몬 master를 CEO로 승격했습니다.");
                } catch (e) {
                  // 승격은 성공, feed 항목 해소만 실패(pending 잔존) — 두 사실을 모두 표시.
                  toast("health", "CEO 승격 완료 · feed 해소 실패",
                    `승격: ${r || "완료"} / feed: ${feedReplyErrorText(e)}`);
                }
              } catch (e) {
                // 승격 실패 — feed_reply 하지 않음(항목 pending 유지·재시도 가능). 실패 사유 표시.
                toast("health", "CEO 승격 실패", String(e));
              }
            } else {
              try {
                await invoke("feed_reply", { requestId: item.request_id, decision, socket: sock }); // 부서 항목은 그 부서 소켓으로(C2)
              } catch (e) {
                toast("health", decision === "allow" ? "승인 실패" : "거부 실패", feedReplyErrorText(e));
              }
            }
          } finally {
            btns.forEach((b) => (b.disabled = false));
            refreshFeed();
            refreshSidebarStatus(); // 결정 직후 집계 배지 즉시 갱신
          }
        });
        btns.push(btn);
        actions.appendChild(btn);
      }
      // ★0.14.44 C3 표지 「요청한 좌석이 종료됨」 — 정보일 뿐 Allow·Deny 는 그대로 두고 「치우기」를 **더한다**(판정 = feedclass.ts isEndedSeatRequest — 다섯 조건 + 오너의 카드 제외).
      if (isEndedSeatRequest(item)) {
        const mark = document.createElement("span");
        mark.className = "fi-ended-mark";
        mark.textContent = ENDED_SEAT_MARK;
        const clear = document.createElement("button");
        clear.textContent = "치우기";
        clear.title = "이 항목만 목록에서 지웁니다(판정이 아닙니다) — 요청한 좌석이 이미 끝나 응답을 받을 쪽이 없습니다.";
        wireFeedDismiss(clear, item.request_id, sock);
        actions.append(mark, clear);
      }
      el.appendChild(actions);
    } else {
      const d = document.createElement("div");
      d.className = "fi-decision";
      d.textContent = item.status === "timeout" ? "⏱ timeout" : `→ ${item.decision}`;
      el.appendChild(d);
    }
    box.appendChild(el);
  };
  for (const item of shown) renderItem(item, headOrigin);
  // ★0.14.44 C2 부서별 묶음 — 머리글("부서 이름 — 대기 N건") + 같은 항목 그리기. 응답 없는 부서는 한 줄 안내(다음 갱신 틱에 다시 확인).
  for (const sec of deptSections) {
    const sItems = sec.items.slice().reverse();
    const sPending = sItems.filter((i) => i.status === "pending");
    const hh = document.createElement("div");
    hh.className = "feed-dept-head";
    hh.textContent = `${sec.label} — 대기 ${sPending.length}건`;
    box.appendChild(hh);
    if (!sec.ok) {
      const down = document.createElement("div");
      down.className = "cc-empty";
      down.textContent = "이 부서는 지금 응답이 없습니다 — 자동으로 다시 확인합니다";
      box.appendChild(down);
      continue;
    }
    if (sec.replyable) renderBulkConfirm(box, sPending, sec.socket); // 응답할 수 없는 부서에는 「모두 확인」을 내지 않는다(누르면 전부 실패)
    const sExpanded = !!sec.socket && feedDeptExpanded.has(sec.socket);
    const sPendingShown = sExpanded ? sPending : sPending.slice(0, PENDING_RENDER_CAP);
    const sHidden = sPending.length - sPendingShown.length;
    if (sHidden > 0) {
      // 부서 묶음에도 본부와 같은 '더 보기' — 넘는 항목을 볼 수도 치울 수도 없는 사각을 만들지 않는다(리뷰 1 의 10번).
      const more = document.createElement("button");
      more.textContent = `대기 ${sHidden}건 더 보기 (총 ${sPending.length}건)`;
      more.title = "대량 렌더는 UI 를 느리게 만들 수 있습니다 — 필요할 때만 펼치세요.";
      const key = sec.socket;
      more.addEventListener("click", () => {
        if (key) feedDeptExpanded.add(key);
        refreshFeed();
      });
      box.appendChild(more);
    }
    const sShown = sPendingShown.concat(sItems.filter((i) => i.status !== "pending").slice(0, Math.max(0, 50 - sPendingShown.length)));
    const origin: FeedOrigin = { socket: sec.socket, label: sec.label, replyable: sec.replyable };
    for (const item of sShown) renderItem(item, origin);
  }
}

// ---------- 자동 업데이트 ----------
//
// ★U9(0.14.41 · 설계 §3 U9): 배지·클릭 창·토스트는 **한 상태**(updState)에서 파생된 **한 보기**
// (updatestate.ts deriveUpdateView)만 그린다. 종전에는 전역 두 개(updateAvailable·packUpdateAvailable)와
// 즉석 판정이 갈라져 ↻ 배지인데 클릭은 본체 창부터 열렸고(R3), 팩 확인 실패는 catch {} 로 삼켜졌으며(R2),
// 판독 실패는 '최신'으로 접혔다(R4). 이제 '최신'은 본체·팩 두 확인이 모두 성공했을 때만 나온다.
// 배지 DOM 을 쓰는 곳은 renderUpdateBadge 하나뿐이다(updatewiring.test.ts 가 센다).
let updState: UpdateState = INITIAL_UPDATE_STATE;
// 단일 비행 — 시작 확인·6시간 폴링·클릭·[다시 확인]이 겹쳐도 curl·업데이터 확인은 한 번만 돈다.
let updRefreshInFlight: Promise<void> | null = null;
// 확인 1회(본체·팩 각각)의 상한. 넘기면: 그 확인은 '실패(응답 시간 초과)'로 기록된다 — '최신'이라 말하지 않고
// 단일 비행이 풀려 다음 확인(클릭·[다시 확인]·6시간)이 다시 시도한다. curl 에 --max-time 이 없어 멈춘 연결이
// 단일 비행을 영구히 붙잡는 것을 막는다. check_update·check_pack_update 는 부작용 없는 조회라 rpcT 의 전제를
// 지킨다(진 쪽이 뒤늦게 끝나도 상태를 바꾸지 않는다 — 결과는 버려진다).
const T_UPD_CHECK = winScaled(60_000);
// ★(0.14.43 · J2) 패치 설치 확인 창을 열기 전 '스마트 앱 컨트롤 상태' 조회의 상한. 넘기면: 안내 문단 없이 확인 창을 연다(조회는 정보일 뿐
// 설치를 막지 않는다 — 이 조회 때문에 창이 멈추면 안 된다). 맥·리눅스는 프로세스를 띄우지 않고 곧바로 null 이라 이 상한에 닿지 않는다.
// 윈도우는 reg.exe 1회(Defender 콜드스타트가 겹쳐도 수 초 안)라 winScaled 로 2배(= 5초)다. 부작용 없는 읽기라 rpcT 의 전제를 지킨다.
// ★(R1F-UA · R2F-UI A3 n9) 이 상한은 **조회 둘**이 쓴다 — 스마트 앱 컨트롤 상태(smart_app_control)와, 켜짐일 때 이어서 묻는 확인 실행 노브(update_checked_launch_enabled). 둘은 차례로 돌아 최악의 대기는
// 상한의 2배(윈도우 5초 × 2 = 10초)다(노브 조회의 실패·시간 초과는 기본값 '켜짐' 으로 접힌다).
const T_SAC = winScaled(2_500);
let updAppVersion = "";
// 클릭 창(열려 있을 때만 존재) — 확인이 끝나면 같은 창을 다시 그린다(창 1개 상한).
let updPanel: HTMLElement | null = null;

function updClock(ms: number): string {
  try {
    return new Date(ms).toLocaleTimeString("ko-KR", { hour: "2-digit", minute: "2-digit" });
  } catch {
    return "";
  }
}

async function updCurrentVersion(): Promise<string> {
  if (updAppVersion) return updAppVersion;
  try {
    updAppVersion = String((await invoke("app_version")) ?? "");
  } catch {
    /* 구 백엔드 — 현재 버전 표시만 빠진다 */
  }
  return updAppVersion;
}

/// 배지 DOM 을 쓰는 **유일한** 자리. hidden 은 style.css .badge[hidden] 짝 규칙이 있어야 실제로 숨는다.
function renderUpdateBadge(v: UpdateView) {
  const badge = document.getElementById("update-badge");
  if (!badge) return;
  badge.hidden = v.badge.hidden;
  badge.textContent = v.badge.text;
  badge.classList.toggle("ok", v.badge.tone === "ok");
  badge.classList.toggle("warn", v.badge.tone === "warn");
  badge.title = v.badge.title;
}

/// 상태가 바뀔 때마다 배지와(열려 있으면) 창을 다시 그린다. 렌더 예외가 부팅·폴링을 죽이지 않게 가둔다.
function renderUpdateAll() {
  try {
    renderUpdateBadge(deriveUpdateView(updState, updClock));
    renderUpdatePanel();
  } catch (e) {
    console.warn("[update] render 실패", e);
  }
}

/// 업데이트 확인. silent=true = 시작 1회·6시간 폴링(토스트만 · 창 금지 — 온보딩 화면 가림 방지 불변식).
/// 본체(check_update · 재시작 경로)와 무중단 팩(check_pack_update · 세션 유지)을 둘 다 확인해 상태에 쓴다.
/// 실패는 삼키지 않고 상태에 기록한다(직전 검증 상태는 '직전 확인 기준'으로만 보존 — fail-safe).
function refreshUpdateState(silent: boolean): Promise<void> {
  if (updRefreshInFlight) return updRefreshInFlight;
  updRefreshInFlight = (async () => {
    updState = { ...updState, checking: true };
    renderUpdateAll();
    const why = (e: unknown): string =>
      e instanceof Error && e.message === "rpc timeout" ? `응답 시간 초과(${Math.round(T_UPD_CHECK / 1000)}초)` : String(e);
    // 리뷰1 F4(선택 · 안전·저비용): 두 invoke 를 동시에 띄운다 — 순차면 둘 다 멈춘 연결일 때 최악
    // 2×T_UPD_CHECK(윈도우 4×)를 기다렸다. 각자 독립 try/catch 로 실패를 삼키지 않는 것은 그대로다
    // (단일 비행·확인마다 상한도 무변경 — updRefreshInFlight·rpcT 래핑 자체는 손대지 않는다).
    const binCheck = async (): Promise<CheckResult> => {
      try {
        return { ok: true, value: await rpcT(invoke("check_update"), T_UPD_CHECK) };
      } catch (e) {
        return { ok: false, error: why(e) };
      }
    };
    const packCheck = async (): Promise<CheckResult> => {
      try {
        return { ok: true, value: await rpcT(invoke("check_pack_update"), T_UPD_CHECK) };
      } catch (e) {
        return { ok: false, error: why(e) };
      }
    };
    const [binR, packR] = await Promise.all([binCheck(), packCheck()]);
    const current = await updCurrentVersion();
    const now = Date.now();
    updState = {
      bin: binFromCheck(updState.bin, binR, current, now),
      pack: packFromCheck(updState.pack, packR, now),
      checking: false,
    };
    renderUpdateAll();
    if (silent) {
      const t = deriveUpdateView(updState, updClock).silentToast;
      if (t) toast("feed", t.title, t.msg);
    }
  })()
    .catch((e) => {
      updState = { ...updState, checking: false };
      renderUpdateAll();
      console.warn("[update] 확인 실패", e);
    })
    .finally(() => {
      updRefreshInFlight = null;
    });
  return updRefreshInFlight;
}

function closeUpdatePanel() {
  if (!updPanel) return;
  updPanel.remove();
  updPanel = null;
}

/// 클릭 창 — 본체·팩 각 행(현재→새 버전 · 실패 사유), 마지막 확인 시각, 설치 버튼(팩 먼저), [다시 확인]·[닫기].
/// 설치는 기존 경로(promptPackInstall·promptBinaryPatch)를 그대로 쓴다 — 설치 로직 무변경.
function openUpdatePanel() {
  if (updPanel) {
    renderUpdatePanel();
    return;
  }
  const ov = document.createElement("div");
  ov.className = "modal-overlay";
  ov.innerHTML =
    `<div class="modal upd-panel"><h3>업데이트</h3><p class="upd-headline"></p>` +
    `<div class="upd-rows"></div><p class="upd-meta"></p><div class="modal-btns"></div></div>`;
  ov.addEventListener("click", (e) => {
    if (e.target === ov) closeUpdatePanel();
  });
  ov.addEventListener("keydown", (e) => {
    if ((e as KeyboardEvent).key === "Escape") closeUpdatePanel();
  });
  document.body.appendChild(ov);
  updPanel = ov;
  renderUpdateAll(); // try/catch 안에서 그린다(렌더 예외가 클릭 처리를 죽이지 않게)
}

function renderUpdatePanel() {
  const ov = updPanel;
  if (!ov) return;
  const v = deriveUpdateView(updState, updClock);
  const head = ov.querySelector(".upd-headline") as HTMLElement | null;
  if (head) {
    head.textContent = v.headline;
    // 리뷰1 F3: 미확인·확인 중 상태의 badge.tone 은 "ok"(색 없음을 뜻하는 중립)이지만, isLatest 가
    // 아닌데 "ok" 클래스를 그대로 쓰면 확인 전·확인 중 문구가 '최신'과 같은 초록으로 보인다.
    // isLatest 일 때만 ok(초록) — 그 밖의 "ok" 톤(미확인·확인 중)은 muted(회색)로 낮춘다.
    const cls = v.isLatest ? "ok" : v.actions.length > 0 ? "alert" : v.badge.tone === "ok" ? "muted" : v.badge.tone;
    head.className = "upd-headline " + cls;
  }
  const rowsEl = ov.querySelector(".upd-rows") as HTMLElement | null;
  if (rowsEl) {
    rowsEl.textContent = "";
    for (const r of v.rows) {
      const row = document.createElement("div");
      row.className = "upd-row " + r.tone;
      const k = document.createElement("span");
      k.className = "upd-k";
      k.textContent = r.label;
      const t = document.createElement("span");
      t.className = "upd-v";
      t.textContent = r.text;
      row.append(k, t);
      rowsEl.appendChild(row);
    }
  }
  const meta = ov.querySelector(".upd-meta") as HTMLElement | null;
  if (meta) meta.textContent = v.meta;
  const btns = ov.querySelector(".modal-btns") as HTMLElement | null;
  if (!btns) return;
  btns.textContent = "";
  const mk = (label: string, cls: string, fn: () => void, disabled = false) => {
    const b = document.createElement("button");
    b.className = cls;
    b.textContent = label;
    b.disabled = disabled;
    b.addEventListener("click", fn);
    btns.appendChild(b);
    return b;
  };
  const closeBtn = mk("닫기", "modal-no", () => closeUpdatePanel());
  mk(updState.checking ? "확인 중…" : "다시 확인", "modal-no", () => void refreshUpdateState(false), updState.checking);
  for (const a of v.actions) {
    if (a === "pack-install")
      mk("팩 무중단 적용", "modal-yes", () => {
        closeUpdatePanel();
        void promptPackInstall();
      });
    else
      mk("본체 패치 설치", "modal-yes", () => {
        closeUpdatePanel();
        void promptBinaryPatch();
      });
  }
  // 기본 포커스는 안전한 쪽(닫기) — confirmModal 관례(무심코 친 Enter 가 설치를 승인하지 않게).
  // 다시 그리면서 포커스 버튼이 지워졌으면(포커스가 body 로 빠짐) 창 안으로 되돌린다 — 키 입력이 창 밖
  // (터미널)으로 새지 않게.
  if (!ov.contains(document.activeElement)) closeBtn.focus();
}

/// 본체(바이너리) 패치 설치 — 오너 지시(2026-07-15)로 인앱 install_update 재배선(구 T5 홈페이지
/// 전용 정책의 실험적 개정). install_update = drain 저장 신호 → 다운로드·서명검증 → .app 교체 →
/// 데몬 핸드오프 → 앱 재시작(부서·노드는 피닉스·resume으로 자동 복원). 진행 표시는
/// update-progress 리스너("upd-bin" sticky)가 전담한다.
/// (윈도우는 drain·핸드오프가 없다 — 받고 서명을 검증한 뒤 설치 프로그램을 실행하고 이 앱은 닫힌다: src-tauri install_update_checked_windows)
// ★(R1F-UA · S3 note 8) 진행 중 표식 — 이 함수가 도는 동안(스마트 앱 컨트롤 조회·확인 창·설치 호출) 다시 불리면 확인 창이 두 번 뜨고 설치 호출이 겹친다.
//   진입하면 올리고 어떤 갈래로 끝나든(조기 return·예외 포함) `finally` 로 내린다. 그 사이 다시 눌린 호출은 설치를 시작하지 않는다(아래 R2F-UI: 안내만 낸다).
//   ★R2F-UI(A3 m4): 그 사이 다시 눌린 호출은 **말없이 무시하지 않고** 안내 1줄을 낸다(notifyBinaryPatchBusy — 팀 만들기 재진입 안내 notifyTeamFlowBusy 와 같은 방식). 받기가 멈추면(플러그인 기본은 상한 없음 ·
//   진행 토스트는 갱신이 없으면 180초 뒤 사라진다) 그 뒤 단추를 눌러도 아무 일도 없던 것이 결함이었다 — 받기에 상한을 거는 것은 느린 회선의 정상 설치를 끊을 수 있어 하지 않는다.
let promptBinaryPatchBusy = false;
/** 본체 패치 설치가 이미 진행 중일 때 다시 눌렀다는 안내 1줄 — 말없이 무시하지 않는다(notifyTeamFlowBusy 와 같은 등급·같은 방식). */
function notifyBinaryPatchBusy(): void {
  toast("watchdog", "패치 설치 진행 중", "받는 중입니다 — 끝난 뒤 다시 시도하세요");
}
async function promptBinaryPatch() {
  if (promptBinaryPatchBusy) {
    notifyBinaryPatchBusy();
    return;
  }
  promptBinaryPatchBusy = true;
  try {
    // ★A7(성찰 확정): install_update 는 앱을 교체·재시작한다 — 리셋 실행 중이면 격리 스레드가
    // 중도 사멸해 manifest(복구 지도) 없는 반쪽 격리가 남는다. 완료 래치 상태에서도 무의미하다.
    if (daemonActionBlocked()) return;
    const ba = binActionable(updState);
    if (!ba) {
      // 창 밖에서 불렸는데 설치할 본체가 없다 — 다시 확인하고 창으로 보여 준다(설치 창을 헛열지 않음).
      openUpdatePanel();
      await refreshUpdateState(false);
      return;
    }
    const v = ba.version;
    // ★(0.14.43 · J2) 설치 전 사실 고지 — Windows 스마트 앱 컨트롤이 켜져 있으면 코드 서명도 평판도 없는 설치 파일의 실행이 막히고, 막히면 업데이트는 설치되지 않은 채
    //   이 앱이 닫히지 않고 그 사실을 알린다(WU — 아래 catch · 앱을 닫으면 다시 열 때도 막힐 수 있다). **켜짐일 때만** 확인 창 본문 끝에 한 문단을 붙인다 — 설치를 막지는 않는다(계속할지는 사용자가 정한다).
    //   조회는 정보일 뿐이라 실패·시간 초과는 '문단 없음'으로 접는다(T_SAC 상한 + catch). 문단이 없으면 본문은 종전과 바이트 동일하다.
    // ★(R1F-UA · S3 minor 4) 켜짐일 때만 '확인 실행'(`CYS_UPDATE_CHECKED_LAUNCH`)이 켜져 있는지 한 번 더 묻는다(같은 상한 T_SAC) — 꺼져 있으면(=0) 막혀도 앱이 알림 없이 닫히므로
    //   "닫히지 않은 채 알려 드립니다" 문장 대신 사실대로 적은 판을 쓴다. 이 조회의 실패·시간 초과는 기본값(켜짐)으로 본다 — 문단 자체를 없애지 않는다.
    let sacNote: string | null = null;
    try {
      const sac = await rpcT(invoke("smart_app_control"), T_SAC);
      const checked = sac === "on" ? await rpcT(invoke("update_checked_launch_enabled"), T_SAC).catch(() => true) : true;
      sacNote = sacPreflightText(typeof sac === "string" ? sac : null, checked !== false);
    } catch {
      sacNote = null;
    }
    // ★(R1F-UA · S3 note 14) 윈도우 분기에는 drain·핸드오프가 없다(src-tauri/src/main.rs 의 핀이 그 사실을 고정한다) — 윈도우에서만 실제 순서를 적는다.
    //   OS 판정은 이 파일의 IS_WINDOWS 다. 맥·리눅스 문안은 종전과 바이트 동일하다(updatenotice.test.ts 가 두 문안을 전문으로 핀한다).
    const how = IS_WINDOWS
      ? "다운로드·서명 검증 뒤 설치 프로그램을 실행합니다(이 앱은 닫히고, 설치가 끝나면 다시 시작됩니다)"
      : "저장(drain) 신호 후 다운로드·서명 검증·교체하고 앱을 재시작합니다";
    const ok = await confirmModal(
      `새 본체 버전 ${v} — 패치 설치`,
      `새 본체(앱) ${v}을 패치 방식으로 설치합니다: ${how}. ` +
        `부서·노드는 재시작 후 자동 복원됩니다(대화 기억 포함). 마지막 미저장분은 손실될 수 ` +
        `있습니다.\n\n지금 설치하시겠습니까? (수동 설치는 홈페이지 www.cysinsight.com)` +
        (sacNote ? `\n\n${sacNote}` : ""),
      "설치",
    );
    if (!ok) return;
    // 0156-WIN5 S1b: 맥·리눅스는 설치 끝에 본부 데몬이 꺼진다(부서 데몬은 그대로다). 받기 전에 재시작 버튼과 같은 저장 확인을 하고, 모르면 묻는다.
    if (!IS_WINDOWS) {
      stickyToast("upd-save", "feed", "↻ 저장 검증", "재시작 전 노드 체크포인트(SESSION_STATE)를 검증하는 중…");
      // 1초 사이 두 번 다 연결이 안 되면 본부가 꺼진 것이고 저장할 좌석도 없다(""): 묻지 않는다. 그 밖의 실패는 모르는 것이다(null).
      const status = () => rpcT(invoke("daemon_status"), T_STATUS).then((s) => (s as { socket_path: string }).socket_path);
      const off = "cannot connect to cysd at ";
      const base = await status()
        .catch((e) => (String(e).startsWith(off) ? new Promise((r) => setTimeout(r, 1000)).then(status) : Promise.reject(e)))
        .catch((e) => (String(e).startsWith(off) ? "" : null));
      const report = base ? await invoke("drain_verify", { timeout: 20, socket: base }).then((r) => r as DrainVerifyReport).catch(() => null) : null;
      dismissToast("upd-save");
      const saved = report?.unreachable?.some((u) => u.kind === "down") ? null : report; // 방금 답한 본부에 연결이 안 됐다: 물은 좌석이 없으니 모르는 것이다
      if (base !== "" && !saved && !(await confirmModal("저장 확인 안 됨", "저장 여부를 확인하지 못했습니다. 그래도 다시 시작할까요?", "그래도 다시 시작"))) return;
      if (saved && !saved.all_saved && !(await confirmModal("일부 노드 저장 미확인", drainVerifyReportText(saved), "그래도 재시작"))) return;
    }
    try {
      await askOverListedSeats((listedOk) => invoke("install_update", { force: true, listedOk }));
      // 성공 시 백엔드가 app.restart()까지 수행 — 후속 UI 처리 없음(진행은 update-progress 리스너).
    } catch (e) {
      dismissToast("upd-bin");
      // ★(0.14.43 · WU) 윈도우: 설치 파일 실행이 막혔으면(`installer_launch_failed:<코드>:<반환값>`) 앱은 닫히지 않은 채 여기로 온다 — J2 알림과 같은 자리·같은
      //   지속 알림(수명 10분·만료 배너)으로 사람 말 문구를 보인다. 그 꼴이 아니면 종전 토스트 그대로다.
      const lf = installerLaunchFailure(String(e), updAppVersion, v);
      const installed = String(e).split("installed_not_restarted:")[1]; // 0156-WIN5 S1b: 설치는 끝났고 다시 시작만 멈췄다
      if (lf) stickyToast(INSTALLER_LAUNCH_FAILED_TOAST_ID, "health", lf.title, lf.body);
      else if (installed) stickyToast("upd-installed", "health", "앱을 직접 다시 켜 주세요", installed);
      else toast("health", "패치 설치 실패", String(e));
    }
  } finally {
    promptBinaryPatchBusy = false;
  }
}

// ── 버전 스큐 세대교체(무중단 rename-swap의 짝) — 메인 + 부서 데몬 ──
// 업데이트 후 구 데몬(lame-duck)이 세션을 보존하는 동안 "데몬 vX ↔ 앱 vY" 스큐를 비차단으로 알린다.
// 강제 재시작 없음(세션 보존 우선). 잃을 세션 0인 노드는 무손실 자동 교대, 세션 있는 노드만 배지+1회 안내.
// ★거버넌스: 부서 교대는 '재기동'일 뿐 CSO 단일소유 생성/폐기 권한을 건드리지 않는다
// (rotate_dept_daemon=cys-dept rotate=데몬 프로세스만 재기동·레지스트리·묘비·CEO 불변).
let rotatingDaemon = false;
// ★[F3] 부서 완전 폐역(purge) 진행 플래그 — purge와 데몬 교대(restart)는 같은 부서 데몬을 동시에 건드리면
// 경합한다. purge는 rotatingDaemon을, restart는 purgingDept를 서로 존중해 상호 배제한다.
let purgingDept = false;
// ★완전 초기화(팩토리 리셋) 진행 플래그 — 리셋은 전 데몬을 죽이므로 restart(부활)·purge와
// 절대 겹치면 안 된다. 세 플래그가 서로를 존중한다(F3 상호 배제 확장).
let factoryResetting = false;
// ★A6(성찰 확정): 리셋 **성공 후 래치**. 성공 시점부터 이 앱 프로세스는 "설치 직후"를 향한
// 반쪽 상태(pack·훅·launchd 부재)다 — 여기서 데몬을 되살리면 pack 없는 유령 데몬이 서고
// 다음 실행 온보딩이 살아있는 데몬 위로 겹쳐 돈다(설계 §4 계약 침식). 종료 전까지 데몬을
// 생성·부활시키는 모든 경로를 영구 차단한다(플래그는 성공 경로에서 절대 해제되지 않는다).
let resetCompleted = false;
// ★W-2 결정 A: start() 의 복원 구간(재설치 심문·레이아웃 복원·newSurface)이 열린 시각 · null = 구간 밖. 이
// 구간과 겹친 완전 초기화는 죽은 데몬에 newSurface 를 보내 빈 화면을 남긴다(reviewer-codex R-1 MAJOR 3). 데몬을
// 기다리는 구간은 이 값이 아니라 백엔드 부팅 관문이 지킨다(setup 태스크 전체에 가드가 걸려 있다).
// 켜기=start() 의 데몬 대기 직후(재설치 안내창이 닫히면 다시 잰다 — W-3-b) · 끄기=start() 가 어떤 식으로든 끝날 때
// (맨 아래 start().finally).
// ★CEO 조건 (가): 불리언이 아니라 시각으로 두는 이유 — start() 가 멈춰 finally 에 닿지 못해도
// resetGateVerdict 가 RESET_GATE_FAIL_OPEN_MS 뒤에는 막지 않는다(툴바 [완전 초기화] 영구 잠김 금지).
let startRestoringSince: number | null = null;

// 데몬 생성·부활 액션이 막힌 사유 — 세 진행 플래그·완료 래치를 하나의 안내 문구로.
function daemonActionBlockedMsg(): string {
  if (resetCompleted)
    return "완전 초기화가 끝났습니다 — 앱을 종료하세요. 다시 실행하면 설치 온보딩이 시작됩니다.";
  if (factoryResetting) return "완전 초기화가 진행 중입니다 — 끝날 때까지 기다려 주세요.";
  if (purgingDept) return "부서 완전 삭제가 진행 중입니다 — 잠시 후 다시 시도하세요.";
  return "데몬 교대·재시작이 진행 중입니다 — 잠시 후 다시 시도하세요.";
}

// 데몬을 새로 만들거나 되살리는 액션의 공통 진입 가드(true면 차단·안내 완료).
function daemonActionBlocked(): boolean {
  if (rotatingDaemon || purgingDept || factoryResetting || resetCompleted) {
    toast("feed", "실행 불가", daemonActionBlockedMsg());
    return true;
  }
  return false;
}
let verSkewBadge: HTMLElement | null = null;
let skewNoticeShown = false; // C: 세션당 1회 능동 안내 플래그(스큐 해소 시 리셋)
// CEO A5004 held the per-department button; TICKET-BUTTON (CEO A6178, 0.15.6) ends the hold: on. Off = no button drawn and restartOneDept does nothing. Here, in the
// rotation region (rotationprobe.test.ts runs it from `let verSkewBadge:`): its tooltip and notice read it.
const DEPT_BUTTON: boolean = true;
// WP12: a refusal stops automatic rotation for this app version. Only a
// successful explicit pre-probe clears it; ordinary errors retain normal retry.
const rotationBlocked = new Set<string>();
const rotationBlockNoticeShown = new Set<string>();
// P4 blocker 1: the latch is per ROUTE, not per app version - a department-arm refusal must
// not stop the rotation of a healthy main (a PC with zero departments probed an unrelated
// shell-selected pair and latched the whole version).
type RotationRoute = "main" | "depts";
function rotationKey(appVer: string, route: RotationRoute) { return `${appVer}|${route}`; }
function rotationIsBlocked(appVer: string, route: RotationRoute) { return rotationBlocked.has(rotationKey(appVer, route)); }
function rotationAllBlocked(appVer: string) { return rotationIsBlocked(appVer, "main") && rotationIsBlocked(appVer, "depts"); }
function rotationRefused(error: unknown): boolean {
  const text = error instanceof Error ? error.message : String(error);
  return text.startsWith("new_daemon_blocked:");
}
function noteRotationBlocked(appVer: string, manual = false, route: RotationRoute = "main") {
  // ASYMMETRIC on purpose. A main-arm refusal still latches BOTH routes (unchanged behaviour:
  // the native pair failing is evidence about this build). A department-arm refusal latches
  // ONLY departments - it says nothing about the app's own sidecars, and treating it as
  // evidence about them is blocker 1 (a PC with no department refused a healthy main).
  rotationBlocked.add(rotationKey(appVer, route));
  if (route === "main") rotationBlocked.add(rotationKey(appVer, "depts"));
  if (manual || !rotationBlockNoticeShown.has(rotationKey(appVer, route))) {
    rotationBlockNoticeShown.add(rotationKey(appVer, route));
    toast("health", "새 실행 파일 확인 실패",
      "새 실행 파일을 실행할 수 있는지 확인하지 못해 남은 교대를 중단했습니다. 차단된 대상의 기존 데몬은 유지됩니다. 위쪽 「↻ 재시작」 버튼으로 다시 확인할 수 있습니다.");
  }
}
async function probeRotationForManual(appVer: string, includeMain = true, includeDepartments = true) {
  // An empty retry must not clear a latch without any probe - and must NOT widen the scope
  // either (widening is what probed a department pair on a PC that has no department).
  if (!includeMain && !includeDepartments) return;
  // One call per route: a refusal is then attributable to the route that produced it without
  // adding an arm tag to the machine-readable `new_daemon_blocked:` vocabulary.
  for (const route of (["main", "depts"] as RotationRoute[])) {
    if (route === "main" ? !includeMain : !includeDepartments) continue;
    try {
      await invoke("probe_rotation_binaries", { includeMain: route === "main", includeDepartments: route === "depts" });
    } catch (e) {
      if (rotationRefused(e)) noteRotationBlocked(appVer, true, route);
      throw e;
    }
    rotationBlocked.delete(rotationKey(appVer, route));
  }
}


// R3 (codex r2 M1): the single place the badge's department targets are built. Every
// retention path goes through here, and identity is the department NAME - appending the
// same department twice made one badge retry force two rotations of a freshly restored seat.
function holdDepts(held: SkewedDept[], add: SkewedDept[]) {
  for (const d of add) if (!held.some((h) => h.name === d.name)) held.push(d);
}

interface SkewedDept {
  name: string;
  socket: string;
  shown?: string;
}

// rotate_daemon/rotate_dept_daemon 래퍼 — force=false면 백엔드가 세션>0 시 "live_sessions:N"로 거부(=보류).
// skipDrain: verified 재시작 경로만 true(사전 drain --verify로 저장 확인됨) — 기본 false는 plain drain(회귀 0).
// A5834 u3: the app's gate refuses with "listed_seats:<n>" and one line per seat when a restore would bring a seat back on
// another conversation than the one it writes (unreadable: "listed_seats:unknown"). The automatic wrappers below keep it held;
// a press asks once with those lines and only then repeats the call with listedOk.
async function askOverListedSeats(call: (listedOk: boolean) => Promise<unknown>): Promise<unknown> {
  try {
    return await call(false);
  } catch (e) {
    const s = String(e);
    if (!s.startsWith("listed_seats:")) throw e;
    const lines = s.split("\n").slice(1).join("\n") || "좌석의 대화 파일을 확인하지 못했습니다.";
    const body = `다시 시작하면 아래 좌석은 지금 쓰는 대화가 아닌 이전 대화로 돌아갑니다. 대화 파일은 지워지지 않습니다.\n\n${lines}\n\n그래도 계속할까요?`;
    if (!(await confirmModal("이전 대화로 돌아갈 좌석", body, "계속"))) throw e;
    return await call(true);
  }
}
async function rotateMainDaemon(force: boolean, skipDrain = false): Promise<"ok" | "held" | "err" | "blocked"> {
  try {
    await invoke("rotate_daemon", { force, skipDrain });
    return "ok";
  } catch (e) {
    return rotationRefused(e) ? "blocked" : String(e).includes("live_sessions:") || String(e).includes("listed_seats:") ? "held" : "err";
  }
}
async function rotateDeptDaemon(name: string, force: boolean, skipDrain = false): Promise<"ok" | "held" | "err" | "blocked"> {
  try {
    await invoke("rotate_dept_daemon", { name, force, skipDrain });
    return "ok";
  } catch (e) {
    return rotationRefused(e) ? "blocked" : String(e).includes("live_sessions:") || String(e).includes("listed_seats:") ? "held" : "err";
  }
}

// ★D5-c(2026-09-17 4라운드): 레지스트리 판독 실패로 부서 열거를 건너뛴 사실을 1줄 알린다 — 주기 호출(5분 스큐 검사)에서는
//   같은 사유가 이어지는 동안 반복하지 않고(상태 전이 시만 · 토스트 폭주 금지), 복구(err=null)되면 기억을 지워 다음 실패를 다시 알린다.
const regReadSkipLast = new Map<string, string>();
function noteRegistryReadSkip(ctx: string, what: string, err: unknown) {
  if (err == null) {
    regReadSkipLast.delete(ctx);
    return;
  }
  const why = String(err).slice(0, 300);
  if (regReadSkipLast.get(ctx) === why) return;
  regReadSkipLast.set(ctx, why);
  toast("watchdog", "부서 레지스트리를 읽지 못했습니다", `${what}. 사유: ${why}`);
}

// 메인+부서 데몬 버전 스큐 감지. 부서 열거=list_depts(레지스트리 SOT — 열린 탭 무관·Windows pipe 포함).
async function detectSkew(
  appVer: string,
): Promise<{ mainSkew: boolean; daemonVer: string; skewedDepts: SkewedDept[] }> {
  let daemonVer = "";
  let mainSkew = false;
  try {
    const st = (await invoke("daemon_status")) as Record<string, unknown>;
    daemonVer = String(st.version ?? "");
    mainSkew = !!(daemonVer && daemonVer !== appVer);
  } catch {
    /* 조회 실패=판정 보류(보수적) */
  }
  // ★F3(리뷰): 부서 열거를 레지스트리 SOT(list_depts)로 — name+socket을 레지스트리에서 직접 얻어
  // deptNameFromSocket(unix 전용 정규식) 의존을 없앤다(Windows named pipe 우회). 죽은 등재 항목은
  // daemon_status(socket) 실패로 skip돼 무해.
  // ★D5-c: 판독 실패는 여전히 빈 목록으로 접는다(부서 스큐 감지·자동 교대를 보수적으로 건너뛴다 — 데몬 무접촉·파괴 없음).
  //   단 무음이 아니게 1줄 알린다(같은 사유 반복 금지 · 복구 시 리셋).
  let regErr: unknown = null;
  const reg = (await invoke("list_depts").catch((e) => {
    regErr = e;
    return { depts: {} };
  })) as {
    depts?: Record<string, { socket?: string; display_name?: string }>;
  };
  noteRegistryReadSkip("skew", "부서 버전 스큐 감지·자동 교대를 건너뜁니다(부서 데몬은 그대로)", regErr);
  const skewedDepts: SkewedDept[] = [];
  for (const [name, meta] of Object.entries(reg.depts ?? {})) {
    const socket = meta.socket;
    if (!socket) continue;
    try {
      const st = (await invoke("daemon_status", { socket })) as Record<string, unknown>;
      const dv = String(st.version ?? "");
      if (dv && dv !== appVer) skewedDepts.push({ name, socket, shown: meta.display_name });
    } catch {
      /* 죽은/전이 중 부서 소켓 skip(무해) */
    }
  }
  return { mainSkew, daemonVer, skewedDepts };
}

function clearSkewBadge() {
  if (verSkewBadge) {
    verSkewBadge.remove();
    verSkewBadge = null;
  }
  skewNoticeShown = false;
}

// 보류(세션>0) 노드만 배지에 반영(멱등 갱신·이미 있으면 갱신·없으면 생성). 부서 스큐 개수 병기.
function showSkewBadge(
  info: HTMLElement,
  appVer: string,
  heldMain: boolean,
  daemonVer: string,
  heldDepts: SkewedDept[],
) {
  if (!verSkewBadge || !verSkewBadge.isConnected) {
    verSkewBadge = document.createElement("span");
    verSkewBadge.className = "ver-skew-badge";
    info.appendChild(verSkewBadge);
  }
  const suffix = heldDepts.length ? ` (+부서 ${heldDepts.length}개)` : "";
  verSkewBadge.textContent = heldMain
    ? `데몬 v${daemonVer} · 앱 v${appVer}${suffix} — 세션 보존 중`
    : `부서 ${heldDepts.length}개가 아직 이전 버전 · 하던 일이 끝나면 재시작하세요`;
  verSkewBadge.title =
    "업데이트가 적용됐지만 실행 중인 세션(마스터·워커·부서)을 보존하기 위해 기존 데몬이 계속 봉사합니다.\n" +
    (heldMain ? "메인 데몬은 위쪽 [↻ 재시작] 버튼으로 다시 시작합니다. " : "") + // F7: the base has no row in the list
    (!heldDepts.length ? "" : DEPT_BUTTON // held for 0.15.6 (CEO A5004): the top button restarts all departments
      ? "클릭하면 부서 목록을 엽니다. 다시 시작은 부서마다 그 줄의 단추로 합니다. 그때까지 부서의 응답이 느릴 수 있습니다."
      : "클릭하면 부서 목록을 엽니다. 다시 시작은 위쪽 「↻ 재시작」 버튼으로 하며, 모든 부서를 함께 다시 시작합니다. 그때까지 부서의 응답이 느릴 수 있습니다.");
  if (rotationIsBlocked(appVer, "main") || rotationIsBlocked(appVer, "depts")) {
    verSkewBadge.textContent = `새 실행 파일 확인 실패 · 앱 v${appVer}`;
    verSkewBadge.title = "자동 교대를 멈췄습니다. 클릭하면 부서 목록을 엽니다.";
  }
  verSkewBadge.onclick = () => { // A4578 S7: opens the list, restarts nothing (RELEASE-PLAN-0156-LANES-684.md A)
    if (!ccOpen) setCcOpen(true);
    setCcTab("tasks");
  };
}

// ── drain --verify 결과 타입(cys 코어 결정론 JSON) ──
type DrainVerifyNode = {
  role: string;
  department?: string;
  surface: string;
  outcome: string; // saved | timeout | delivery_failed | unverifiable | skipped_restoring
  detail: string;
  pending_undelivered?: number;
};
type DrainVerifyReport = {
  all_saved: boolean;
  total: number;
  summary: { saved: number; timeout: number; delivery_failed: number; unverifiable: number; skipped_restoring: number };
  nodes: DrainVerifyNode[];
  pending_loss_warning?: { role: string; surface: string; pending_undelivered: number }[];
  unreachable?: DrainUnreachable[]; // ★U4-B2②(가산 필드 · 구버전 cys 는 부재)
};

// ★[F2] 검증은 nonce '마커 기입'만 확인한다 — 노드가 마커 앞에서 SESSION_STATE 내용을 실제로 최신화했는지는
// 보증하지 못한다(형식적 순응 한계·내용 최신성은 노드 책임). 라벨을 "마커 확인"으로 완화해 과대주장 금지.
const OUTCOME_LABEL: Record<string, string> = {
  saved: "체크포인트 마커 확인",
  timeout: "마커 미확인(시간초과)",
  delivery_failed: "지시 전달 실패(입력 미제출)",
  unverifiable: "검증 불가(구버전 데몬)",
  skipped_restoring: "복원 중 — 건너뜀",
};

// 부분 실패 노드를 사람이 읽을 리포트로. 마커 확인된 노드는 생략, 미확인만 나열한다.
function drainVerifyReportText(r: DrainVerifyReport): string {
  const bad = r.nodes.filter((n) => n.outcome !== "saved");
  const lines = bad.map(
    (n) => `• ${n.department ? n.department + " / " : ""}${n.role} (${n.surface}): ${OUTCOME_LABEL[n.outcome] ?? n.outcome}`,
  );
  // ★U4-B2②: 연결은 됐는데 응답 없던 데몬(unresponsive)도 저장 미확인 사유다(down 은 정보성 — 제외).
  lines.push(...drainVerifyUnresponsiveLines(r.unreachable));
  return (
    `${r.total}개 노드 중 ${r.summary.saved}개만 체크포인트 마커가 확인됐습니다.\n\n` +
    `${lines.join("\n")}\n\n` +
    "대화 원문은 재시작 후 트랜스크립트로 복원됩니다. 이 확인은 마커 기입만 보증하며, 위 노드를 포함해 각 노드의 증류 체크포인트(SESSION_STATE·TODO) 내용 최신성은 노드 책임입니다.\n\n" +
    "그래도 지금 재시작하시겠습니까?"
  );
}

// 데몬 재시작 코어 — 메인 + 살아있는 부서를 force 순차 교대한다(종료 → 새 데몬 기동 → 피닉스·resume 복원).
// skipDrain=true면 rotate가 이중 drain을 생략(verified 경로: 사전 drain --verify로 저장 확인됨),
// false면 rotate가 plain drain(기존 거동·폴백). 앱 재시작 없음 — GUI는 새 데몬에 자동 재연결.
// 죽은 부서 소켓은 skip(detectSkew 동형 — 부서 부활은 CSO·피닉스 소유).
// P4 blocker 1: ONE enumeration, used by BOTH the probe scope and the rotation loop -
// enumerating twice can answer differently (a department can appear or die between the two)
// and that is exactly how a probe scope stops matching what is rotated.
async function liveDeptRoster(): Promise<{ names: string[]; sockets: Record<string, string>; shown: Record<string, string> }> {
  let regErr: unknown = null;
  const reg = (await invoke("list_depts").catch((e) => { regErr = e; return { depts: {} }; })) as {
    depts?: Record<string, { socket?: string; display_name?: string }>;
  };
  if (regErr != null)
    toast("watchdog", "부서 레지스트리를 읽지 못했습니다", `부서 데몬 교대를 건너뜁니다(본부만 재시작 · 부서는 그대로). 사유: ${String(regErr).slice(0, 300)}`);
  const names: string[] = [];
  const sockets: Record<string, string> = {}, shown: Record<string, string> = {};
  for (const [name, meta] of Object.entries(reg.depts ?? {})) {
    if (!meta.socket) continue;
    try {
      await invoke("daemon_status", { socket: meta.socket });
    } catch {
      continue; // 죽은/전이 중 부서 소켓 skip(무해)
    }
    names.push(name);
    sockets[name] = meta.socket;
    shown[name] = `부서 ${meta.display_name || name}`;
  }
  return { names, sockets, shown };
}

/// A4578 A5 P4: shown again before each daemon, because one toast lives 180 s (toastttl.ts) and a stop can take 45 s. Limit:
/// one single call of more than 180 s (a slow department start) still outlives it.
function daemonStepToast(id: "rotate-daemon" | "restart-daemon", who: string, i: number, n: number) {
  const [title, verb] = id === "rotate-daemon" ? ["↻ 데몬 교대", "교대 중"] : ["↻ 데몬 재시작", "재시작 중"];
  stickyToast(id, "feed", title, `${who} ${verb} (${i}/${n}) — 노드를 닫는 중입니다. 최대 1분 걸릴 수 있습니다.`);
}

async function restartAllDaemons(skipDrain: boolean, roster?: Awaited<ReturnType<typeof liveDeptRoster>>, appVer_of_restart = ""): Promise<{ failedDepts: string[]; deptRestoreFailed: boolean }> {
  // R2 1A (gemini): R1 deleted the latch from manualRestartAllDaemons's catch and added none
  // here, so a rotate refusal AFTER a passing pre-probe latched nothing, showed no toast and
  // was retried on the next tick. The measured R1 sequence was ["main","first","main","first"].
  daemonStepToast("restart-daemon", "본부", 1, 1 + (roster?.names.length ?? 0));
  try {
    await askOverListedSeats((listedOk) => invoke("rotate_daemon", { force: true, skipDrain, listedOk }));
  } catch (e) {
    if (rotationRefused(e)) noteRotationBlocked(appVer_of_restart, true, "main");
    throw e;
  }
  // 부서 열거=list_depts(레지스트리 SOT) + daemon_status 생존 확인 — detectSkew 동형(죽은 등재 skip).
  // ★D5-c: 판독 실패는 빈 목록으로 접되(부서 교대 생략 · 본부만 재시작 · 부서 데몬 무접촉) 사용자 동작이므로 매번 1줄 알린다.
  const live = roster ?? (await liveDeptRoster());
  let deptRestoreFailed = false;
  const failedDepts: string[] = [];
  for (const [i, name] of live.names.entries()) {
    daemonStepToast("restart-daemon", live.shown[name], i + 2, 1 + live.names.length);
    try {
      const info = (await askOverListedSeats((listedOk) => invoke("rotate_dept_daemon", { name, force: true, skipDrain, listedOk }))) as { restore_ok?: boolean };
      if (info?.restore_ok === false) deptRestoreFailed = true;
    } catch (e) {
      if (rotationRefused(e)) { noteRotationBlocked(appVer_of_restart, true, "depts"); throw e; }
      failedDepts.push(name);
    }
  }
  return { failedDepts, deptRestoreFailed };
}

function restartResultToast(failedDepts: string[], deptRestoreFailed: boolean) {
  if (failedDepts.length)
    toast("health", "⚠ 일부 부서 재시작 실패", `메인 데몬은 재시작됐으나 부서 교대가 실패했습니다: ${failedDepts.join(", ")} — 상태를 점검하세요.`);
  else if (deptRestoreFailed)
    toast("health", "⚠ 재시작 후 부서 복원 실패", "데몬은 재시작됐으나 일부 부서 노드 복원이 실패했습니다 — 상태를 점검하세요.");
  else toast("watchdog", "✅ 데몬 재시작 완료", "데몬이 다시 시작됐습니다. 부서·노드 복원이 진행됩니다.");
}

// ── 상시 "↻ 재시작" 버튼(초보자용) — "저장 검증 후 자동 재시작" 흐름 ──
// 1) 확인 모달[저장 후 재시작/취소] → 2) drain --verify(feature-detect)로 노드별 체크포인트 저장 검증
// → 3) green(all_saved)이면 자동 진행(skipDrain=true), 부분 실패면 노드별 리포트+[그래도 재시작/취소].
// cys 코어가 --verify를 미지원하면(구버전) plain drain 폴백(skipDrain=false)+경고. '무손실' 표현 금지 —
// 대화 원문은 트랜스크립트 복원, 이 기능은 증류 체크포인트(SESSION_STATE·TODO) 최신성만 보증한다.
async function manualRestartAllDaemons() {
  // ★[F3]+A6: purge·완전 초기화 진행 중이거나 **초기화 완료 래치**가 걸렸으면 재시작을 막는다
  // (완료 후 재시작은 pack 없는 유령 데몬을 세워 "설치 직후" 계약을 무음 침식한다).
  if (daemonActionBlocked()) return;
  let appVer = "";
  let roster: Awaited<ReturnType<typeof liveDeptRoster>> = { names: [], sockets: {}, shown: {} };
  rotatingDaemon = true;
  try {
    appVer = (await invoke("app_version")) as string;
    if (!appVer) throw new Error("앱 버전을 확인하지 못했습니다.");
    // P4 blocker 1: the probe scope is a measurement, not an assumption - enumerate the live
    // departments first and probe only the routes this restart will actually rotate.
    roster = await liveDeptRoster();
    await probeRotationForManual(appVer, true, roster.names.length > 0);
    const ok = await confirmModal(
      "데몬 재시작",
      "재시작 전에 각 노드의 체크포인트(SESSION_STATE·TODO) 저장을 먼저 검증합니다. 검증이 끝나면 데몬(메인+부서)을 " +
        "다시 켜고 부서·노드의 대화 기억을 트랜스크립트로 복원합니다.\n\n지금 저장을 검증하고 재시작하시겠습니까?",
      "저장 후 재시작",
    );
    if (!ok) return;
    // 1) 저장 검증(drain --verify) — feature-detect. 미지원/실패 시 plain drain 폴백.
    stickyToast("restart-daemon", "feed", "↻ 저장 검증", "재시작 전 노드 체크포인트(SESSION_STATE)를 검증하는 중…");
    let verify: DrainVerifyReport | null = null;
    // [F5] 폴백 사유 분기: "unsupported"(구버전 미지원) vs "verify_failed"(크래시/하드캡). 둘 다 plain
    // drain 폴백(skipDrain=false)이나 UI 문구는 정직하게 다르게 표기한다("무손실" 표현 없음).
    let fallback: ReturnType<typeof classifyDrainVerifyFallback> = null;
    try {
      verify = (await invoke("drain_verify", { timeout: 20 })) as DrainVerifyReport;
    } catch (e) {
      fallback = classifyDrainVerifyFallback(String(e));
      if (!fallback) throw e; // 알 수 없는 에러는 상위 catch로
    }
    if (fallback) {
      dismissToast("restart-daemon");
      const t = drainVerifyFallbackToast(fallback);
      toast("health", t.title, t.body);
      stickyToast("restart-daemon", "feed", "↻ 데몬 재시작", "저장 후 데몬을 다시 시작하는 중… 부서·노드를 자동 복원합니다.");
      const { failedDepts, deptRestoreFailed } = await restartAllDaemons(false, roster, appVer);
      dismissToast("restart-daemon");
      restartResultToast(failedDepts, deptRestoreFailed);
      return;
    }
    // 2) 부분 실패면 노드별 리포트 + [그래도 재시작/취소]. green(all_saved)이면 자동 진행.
    if (verify && !verify.all_saved) {
      dismissToast("restart-daemon");
      const proceed = await confirmModal("일부 노드 저장 미확인", drainVerifyReportText(verify), "그래도 재시작");
      if (!proceed) {
        rotatingDaemon = false;
        return;
      }
    }
    // 3) verified 재시작 — 사전 검증했으므로 rotate는 이중 drain 생략(skipDrain=true).
    stickyToast("restart-daemon", "feed", "↻ 데몬 재시작", "저장 검증 완료 — 데몬을 다시 시작하고 노드를 복원하는 중…");
    const { failedDepts, deptRestoreFailed } = await restartAllDaemons(true, roster, appVer);
    dismissToast("restart-daemon");
    // 재시작 창 큐 보존[A3-F3]: 인메모리 미배달 push는 재시작에 유실된다 — 정직하게 고지(무음 유실 금지).
    const pendingLost = (verify?.pending_loss_warning ?? []).reduce((a, p) => a + (p.pending_undelivered || 0), 0);
    if (pendingLost > 0)
      toast("health", "미배달 push 유실", `재시작으로 미배달 큐 ${pendingLost}건이 유실됩니다(대화 원문은 트랜스크립트로 복원).`);
    restartResultToast(failedDepts, deptRestoreFailed);
  } catch (e) {
    dismissToast("restart-daemon");
    if (!rotationRefused(e)) toast("health", "데몬 재시작 실패", String(e));
  } finally {
    rotatingDaemon = false;
  }
}

// 시작 시 1회 + 5분 주기(B) — 스큐 재검·배지 멱등 갱신·무손실 자동 교대·1회 능동 안내(C).
async function checkVersionSkew() {
  if (rotatingDaemon || purgingDept || factoryResetting || resetCompleted) return; // 교대·purge·초기화 진행/완료 중 중복 발동 방지(주기 타이머·수동 클릭) [F3+A6]
  let appVer = "";
  try {
    appVer = (await invoke("app_version")) as string;
  } catch {
    return;
  }
  if (!appVer) return;
  const info = document.getElementById("daemon-info");
  if (!info) return;
  const { mainSkew, daemonVer, skewedDepts } = await detectSkew(appVer);
  // Recheck after asynchronous reads: a manual probe/confirmation may now own rotation.
  if (rotatingDaemon || purgingDept || factoryResetting || resetCompleted) return;
  if (rotationAllBlocked(appVer)) {
    showSkewBadge(info, appVer, mainSkew, daemonVer, skewedDepts);
    return;
  }
  if (!mainSkew && skewedDepts.length === 0) {
    clearSkewBadge();
    return;
  }
  // 무손실 자동 교대(세션 0인 노드만 — 백엔드 게이트가 force=false로 판정). 보류(세션>0·"held")만 남긴다.
  // ★F3(리뷰): "held"(세션 보유 보류)뿐 아니라 "err"(카운트·교대 실패)도 배지 대상에 포함 —
  // 스큐가 사용자에게 계속 보이게(구 배지 가시성 보존). 실패는 다음 tick 재검·재시도로 자가 교정된다.
  // 참고: F1로 카운트 실패는 "live_sessions:unknown"→래퍼가 "held" 분류, "err"는 그 외 교대 실패.
  let heldMain = false;
  const heldDepts: SkewedDept[] = [];
  rotatingDaemon = true;
  try {
    // R2 1C (gemini) / codex: a route that is SKIPPED because it is blocked must still be
    // retained in the displayed held set, or the tick ends with nothing held and
    // clearSkewBadge() wipes the retry badge the user needs to click.
    if (mainSkew && rotationIsBlocked(appVer, "main")) heldMain = true;
    if (mainSkew && !rotationIsBlocked(appVer, "main")) {
      const r = await rotateMainDaemon(false);
      if (r === "blocked") {
        noteRotationBlocked(appVer, false, "main");
        heldMain = true;
        holdDepts(heldDepts, skewedDepts);
      } else if (r === "held" || r === "err") heldMain = true;
    }
    if (rotationIsBlocked(appVer, "depts")) holdDepts(heldDepts, skewedDepts);
    if (!rotationIsBlocked(appVer, "depts")) {
      for (let index = 0; index < skewedDepts.length; index++) {
        const d = skewedDepts[index];
        const r = await rotateDeptDaemon(d.name, false);
        if (r === "blocked") {
          noteRotationBlocked(appVer, false, "depts");
          holdDepts(heldDepts, skewedDepts.slice(index));
          break;
        }
        if (r === "held" || r === "err") holdDepts(heldDepts, [d]);
      }
    }
  } finally {
    rotatingDaemon = false;
  }
  if (!heldMain && heldDepts.length === 0) {
    clearSkewBadge(); // 전부 무손실 자동 교대됨 — 배지 없음
    return;
  }
  showSkewBadge(info, appVer, heldMain, daemonVer, heldDepts);
  // The user has already been told by the refusal toast - ANY blocked route suppresses the
  // generic skew notice. Only the early return above uses the stricter all-routes predicate.
  if (!rotationIsBlocked(appVer, "main") && !rotationIsBlocked(appVer, "depts") && !skewNoticeShown) {
    // C: 자동 교대가 보류/실패로 남을 때 1회 안내(sticky 아님 — 8초 auto-dismiss)
    skewNoticeShown = true;
    toast("feed", "새 버전 준비", heldMain // A4578 S7 F7: the base is restarted by the top button (the departments with it)
      ? `새 버전 v${appVer} 준비 — 하던 일이 끝나면 위쪽 [↻ 재시작] 버튼으로 다시 시작하세요.`
      : DEPT_BUTTON
        ? `새 버전 v${appVer} 준비 — 하던 일이 끝나면 상태바 배지를 눌러 부서마다 재시작하세요. 그때까지 부서의 응답이 느릴 수 있습니다.`
        : `새 버전 v${appVer} 준비 — 하던 일이 끝나면 위쪽 「↻ 재시작」 버튼으로 모든 부서를 함께 다시 시작하세요. 그때까지 부서의 응답이 느릴 수 있습니다.`);
  }
}

/// 무중단 팩 설치 — install_pack_update(세션·데몬 생존, app.restart 없음) 호출.
/// 진행/완료/경고는 pack-progress·pack-updated·update-warning 리스너가 표시한다(아래 startup).
/// ★"재시작" 확인 다이얼로그를 띄우지 않는다 — 세션이 죽지 않는 게 바이너리 경로와의 핵심 차이.
async function promptPackInstall() {
  // ★A7: 팩 설치는 격리로 이동 중인 ~/.cys/pack 을 재생성한다 — 리셋 진행/완료 중 금지.
  if (daemonActionBlocked()) return;
  const pa = packActionable(updState);
  if (!pa) {
    openUpdatePanel();
    await refreshUpdateState(false);
    return;
  }
  const pv = pa.version;
  // 지속형 토스트: pack-progress 리스너가 갱신하고 pack-updated/update-warning이 dismiss한다.
  stickyToast("upd-pack", "feed", "↻ 무중단 팩 업데이트", `팩 ${pv} 적용 중… 세션·데몬 유지(재시작 없음).`);
  try {
    await invoke("install_pack_update", { manifestUrl: pa.manifestUrl || undefined });
    // 성공(또는 degraded)은 pack-updated/update-warning 리스너가 후속 처리(sticky도 거기서 dismiss).
  } catch (e) {
    dismissToast("upd-pack"); // 완료 이벤트 없이 reject된 경로 — 진행 토스트를 내린다.
    // 백엔드가 update-error도 emit하지만, join/실행 단계 실패는 emit 없이 reject되므로 여기서 표시.
    toast("health", "팩 업데이트 실패", String(e));
  }
}

/// Update 버튼 — ★U9: 클릭하면 **늘** 상태 창을 연다(캐시로 본체 설치 창부터 열던 R3 제거). 창을 먼저
/// 띄우고('확인 중…') 다시 확인이 끝나면 같은 창을 새 결과로 그린다. 설치는 창의 버튼으로만(창 1개 상한).
async function onUpdateButton() {
  openUpdatePanel();
  await refreshUpdateState(false);
}

/// 간단한 확인 모달 (WKWebView confirm 회피). resolve(true/false).
// ───────── 07 Command Palette (⌘K) — 순수 DOM 오버레이 + fuzzy + 액션 큐레이션 ─────────
// 흡수: 팔레트 메커니즘(모달·fuzzy·키 라우팅)=webview primitive. 액션 큐레이션(역할 점프·재기동·60% cycle·feed 승인)=cysjavis 처방 solution.
// org_status Tauri 커맨드(src-tauri/src/main.rs `org_status`)·기존 setFocus/confirmModal/send_input/feed_list/feed_reply 재사용. 데몬 무변경.

// 팔레트 1개 행 — cmux 액션 스키마(title/subtitle/keywords/confirm) adapt.
interface PaletteItem {
  id: string; // 안정 키(중복 dedupe·테스트용). 예: "node:<socket>#<sid>", "act:restart-cso"
  title: string; // 표시 라벨(역할/제목/액션명)
  subtitle?: string; // 보조 설명(surface_ref·idle·context_pct 등)
  keywords?: string; // 추가 검색어(role 별칭·한글/영문 동의어). title+subtitle+keywords가 매칭 대상
  action: () => void | Promise<void>;
  confirm?: { title: string; body: string }; // 있으면 실행 전 confirmModal 통과 요구(파괴적 액션)
}

// org.status surface 1개의 webview 타입(필요 필드만 — 데몬 핸들러 handlers.rs org.status arm와 일치)
interface OrgSurface {
  surface_id: number;
  surface_ref: string; // "surface:N"
  role: string | null;
  title: string | null;
  idle_secs: number;
  agent: string | null;
  agent_alive: boolean | null;
  pending_input_bytes?: number | null;
  pending_input_human_bytes?: number | null;
  status: { state: string; context_pct: number | null; task: string | null; age_secs: number } | null;
  usage?: { ctx_pct: number | null } | null; // ★WP6-2 데몬 실측(org.status "usage" 키) — pickCtx 가 status 보다 먼저 읽는다
}

// 쿼리 문자가 순서대로 부분 등장하면 매치. 점수 = 연속 매치 보너스 + 시작 보너스(낮을수록 우위는 -로 정렬).
// 반환 null = 비매치. 공백 쿼리는 전부 매치(score 0). 의존성 0(서브시퀀스 매처 자체 구현).
function fuzzyScore(query: string, text: string): number | null {
  const q = query.toLowerCase().trim();
  if (q === "") return 0;
  const t = text.toLowerCase();
  let qi = 0,
    score = 0,
    run = 0,
    prevIdx = -1;
  for (let ti = 0; ti < t.length && qi < q.length; ti++) {
    if (t[ti] === q[qi]) {
      run = prevIdx === ti - 1 ? run + 1 : 0;
      score += 1 + run * 2 + (ti === 0 ? 3 : 0); // 연속·선두 가중
      prevIdx = ti;
      qi++;
    }
  }
  return qi === q.length ? -score : null; // 전부 매치해야 통과, 음수=좋을수록 작음
}

function filterPalette(items: PaletteItem[], query: string): PaletteItem[] {
  const scored: { it: PaletteItem; s: number }[] = [];
  for (const it of items) {
    const hay = `${it.title} ${it.subtitle ?? ""} ${it.keywords ?? ""}`;
    const s = fuzzyScore(query, hay);
    if (s !== null) scored.push({ it, s });
  }
  scored.sort((a, b) => a.s - b.s); // 음수 점수 오름차순 = 높은 매치 우선
  return scored.map((x) => x.it);
}

// 점프: 다른 ws일 수 있으므로 ws 전환 2단계(ws-tab mousedown 레퍼런스 차용). setFocus(기존)는 활성 ws의 pane만 본다.
function jumpToSurface(sid: number, socket?: string) {
  const wsIdx = workspaces.findIndex(
    (w) => (w.socket ?? undefined) === (socket ?? undefined) && collectSids(w.tree).includes(sid),
  );
  if (wsIdx >= 0 && wsIdx !== activeWs) {
    activeWs = wsIdx;
    render();
  }
  setFocus(sid); // 현재 활성 ws의 pane만 잡으므로 전환 후 호출
}

// ★#4-b: 부서 워크스페이스(socket)로 전환한다 — surface 를 특정하지 않는 판(jumpToSurface 형제).
// 승인 Feed 의 '이 부서로 이동'이 쓴다. 결과를 **세 갈래로 사실대로** 돌려 호출부가 오안내하지
// 않게 한다 — 조용히 아무 일도 안 하거나 틀린 사유를 말하면 '눌러도 안 되는 버튼'이 된다.
//   "switched" = 그 워크스페이스가 활성이다(이미 활성이었던 경우 포함 — 결과 상태가 같다)
//   "pending"  = 부서 데몬 기동 중인 placeholder 로 전환했다(★F6② — '닫힌 탭'이 **아니다**)
//   "missing"  = 그 socket 의 탭이 실제로 없다(레지스트리 잔재)
function switchToWorkspaceBySocket(socket: string): DeptSwitchOutcome {
  // 판정(어느 탭이며 세 갈래 중 무엇인가)은 `deptlabel.ts` 의 순수 `pickDeptWorkspace` 가
  // 한다 — 여기 남는 것은 **부작용**(활성 전환·재그림·포커스)뿐이다. 판정을 순수부로 뺀
  // 이유는 이 함수가 모듈-private 이라 핀이 닿지 못했기 때문이다(deptlabel.test.ts 가 박제).
  const { outcome, index } = pickDeptWorkspace(workspaces, socket);
  if (outcome === "missing") return outcome;
  if (index !== activeWs) {
    activeWs = index;
    render();
    // pending placeholder 에는 pane 이 없다(collectSids=[]) — setFocus 는 자연히 생략된다.
    const first = collectSids(current().tree)[0];
    if (first != null) setFocus(first); // ws-tab mousedown 과 동일 2단계(전환 후 포커스)
  }
  return outcome;
}

// 60% cycle: hot 노드를 순차 점프(모듈 전역 cursor로 라운드로빈).
let hotCycleCursor = 0;
function cycleHotNodes(hot: OrgSurface[], socket?: string) {
  if (hot.length === 0) return;
  const s = hot[hotCycleCursor % hot.length];
  hotCycleCursor++;
  jumpToSurface(s.surface_id, socket);
  toast("feed", "60% cycle", `${s.role} · ctx ${pickCtx(s).pct}% (${hotCycleCursor % hot.length || hot.length}/${hot.length})`); // ★WP6-2 같은 축
}

// 재기동: role의 첫 surface로 주입. 사람 초안은 보류하고, 전체 잔여가 있으면 clear_first로
// 선정리한다(사람 축 미보고 시 데몬이 재검사). 데몬이 CR을 붙이므로 본문은 개행 없이 보낸다.
// 전체 잔여가 0·미보고이면 종전 명령+개행 경로를 유지한다(launch-agent 미등록 pane 호환).
// ★R5 machineOrigin: 이 명령문은 UI 코드가 만든 것이므로 배달 원장에 기록돼야 한다(자동 제출까지
// 하므로 대상 pane 의 훅이 그대로 프롬프트로 본다 — 표식이 없으면 오너 임무로 기록된다).
async function restartNode(role: string, cmd: string, surfaces: OrgSurface[], socket?: string) {
  const target = surfaces.find((s) => s.role === role && !(s.status?.state === "offline"));
  if (!target) {
    toast("watchdog", "재기동 실패", `${role} 노드 없음`);
    return;
  }
  jumpToSurface(target.surface_id, socket);
  const plan = planRestartInject(cmd, target);
  if (plan.mode === "refuse") {
    toast("watchdog", "재기동 보류", plan.reason);
    return;
  }
  // ★(0.14.39 · 적대 major ②ⓑ) 데몬 거부를 **삼키지 않는다**. 종전에는 try/catch 가 없어
  //   `clear_first_unsupported`·초안 게이트 거부가 토스트 한 줄 없이 사라졌다(unhandled
  //   rejection). 보류 팔에만 토스트가 있어, 기계가 막힌 경우에만 화면이 조용한 비대칭이었다.
  //   여기서 삼키고 토스트만 내는 이유: 팔레트 `run` 의 catch 는 **그 밖의 액션**을 위한 그물이라,
  //   여기서 rethrow 하면 같은 사고에 토스트가 둘 뜬다.
  try {
    await invoke("send_input", {
      socket: socket ?? null,
      surfaceId: target.surface_id,
      data: plan.data,
      clearFirst: plan.clearFirst,
      machineOrigin: true,
    });
  } catch (e) {
    toast("watchdog", "재기동 실패", restartInvokeFailureReason(e));
  }
}

// feed 승인(팔레트 액션): **대상이 확정된 뒤에만** 노출한다 — 아래 buildPaletteItems 가
// feed_list 로 실제 대상을 뽑아 confirm 본문에 kind·title·request_id 를 박고, 그 항목의
// request_id 를 이 함수에 넘긴다.
//
// ★종전 설계의 결함 3종(적대검증 2R major — 전부 이 라운드에서 수리):
//  ① **맹목 승인**: 인자 없이 호출돼 실행 시점에 스스로 [0] 을 골랐고 confirm 본문은 "가장
//    오래된 pending 요청을 Allow 합니다." 뿐이었다 — 오너는 **무엇을 승인하는지 모른 채**
//    눌렀다. 팔레트 조회와 실행 사이에 새 항목이 끼어들면 대상이 바뀌기까지 했다.
//  ② **데몬 감지 항목 오승인**: 데몬이 화면 패턴으로 올린 approval 은 waiter 가 없어 Allow 가
//    앱에 아무 영향도 못 준다(그래서 CC 패널에서는 Allow 를 없애고 '점프+치우기'로 바꿨다).
//    그런데 이 액션은 같은 항목을 그대로 allow 로 소각해, 패널에서 없앤 기만 버튼이 팔레트에
//    살아 있었다. 이제 아래 게이트가 그 항목을 **대상에서 제외**한다(패널과 동일 술어 재사용).
//  ③ **소켓 불일치**: 노출 게이트는 활성 ws 소켓의 org_status.feed.pending 이었는데 실제
//    feed_reply 는 **기본 데몬** 고정이다(src-tauri feed_reply = default_socket()). 부서 ws 에서
//    누르면 무관한 본부 항목이 승인됐다. 이제 게이트도 실행과 같은 기본 데몬 feed_list 다.
async function approveFeedItem(requestId: string) {
  try {
    await invoke("feed_reply", { requestId, decision: "allow" });
    toast("feed", "✅ feed 승인", requestId);
  } catch (e) {
    // 종전엔 await 결과를 버려 실패가 무음이었다(거부 시 unhandled rejection) — 사유를 표시한다.
    toast("health", "feed 승인 실패", feedReplyErrorText(e));
  } finally {
    refreshFeed();
    refreshSidebarStatus(); // 승인 직후 집계 배지 즉시 갱신
  }
}

// Ghost owner action. Step 1 reads one composer frame (no token); step 2 runs only after the owner confirms that frame.
interface PendingInputFrame {
  input_gen?: number | null;
  output_gen?: number | null;
  pending_bytes?: number | null;
  human_bytes?: number | null;
  rows?: number | null;
  cols?: number | null;
}
async function resetPendingInputRecord(s: OrgSurface, label: string, sock: string | undefined) {
  let frame: PendingInputFrame;
  try {
    frame = (await invoke("pending_input_frame", { socket: sock ?? null, surfaceId: s.surface_id })) as PendingInputFrame;
  } catch (e) {
    toast("health", "Pending-input record not reset", String(e));
    return;
  }
  if (frame?.output_gen == null) {
    toast("health", "Pending-input record not reset", "The pane was drawing; open the action again.");
    return;
  }
  const ok = await confirmModal(
    "Reset pending-input record",
    `${label} (${s.surface_ref})\n` +
      `Recorded: ${frame.pending_bytes ?? "?"} bytes pending, ${frame.human_bytes ?? "?"} typed by a person (pane ${frame.rows ?? "?"}x${frame.cols ?? "?"}).\n\n` +
      "Look at the whole input area before you confirm. Draft text can be scrolled out of view above the visible lines,\n" +
      "or clipped at the right edge or below the last visible row of a narrow or short pane.\n" +
      "Confirm only if the composer is really empty, with no draft text scrolled or clipped out of view.\n\n" +
      "This resets the record only. No key is sent to the pane and nothing is submitted;\n" +
      "normal delivery checks still apply. If the pane changes before you confirm, nothing is reset.\n\n" +
      "입력 영역 전체(위로 스크롤되어 안 보이는 줄, 오른쪽·아래로 잘린 글자 포함)가 정말 비어 있을 때만 확인하세요. 기록만 지우며 좌석에 키를 보내지 않습니다.",
    "Reset record",
    "Cancel",
  );
  if (!ok) return;
  try {
    await invoke("reset_pending_input", { socket: sock ?? null, surfaceId: s.surface_id, frame });
    toast("watchdog", "Pending-input record reset", "Normal delivery checks still apply.");
  } catch (e) {
    toast("health", "Pending-input record not reset", String(e));
  }
}

// org.status로 노드 행 생성 + 빌트인 액션 행 추가. socket = 활성 ws socket(1차: 단일 소켓).
async function buildPaletteItems(): Promise<PaletteItem[]> {
  const items: PaletteItem[] = [];
  const sock = current()?.socket; // undefined=기본 데몬
  let org: { surfaces?: OrgSurface[]; feed?: { pending: number } } = {};
  try {
    org = (await invoke("org_status", { socket: sock ?? null })) as { surfaces?: OrgSurface[]; feed?: { pending: number } };
  } catch {
    /* 데몬 미응답시 노드행 생략 — 빌트인 액션은 항상 표시 */
  }

  // ── (1) 노드 점프 행 ──
  for (const s of org.surfaces ?? []) {
    const role = s.role ?? "";
    const ctx = pickCtx(s).pct; // ★WP6-2 실측 > 신선한 자기보고 · 결측 null
    const label = `${role || "(no role)"} · ${s.title ?? s.surface_ref}`;
    const sub =
      `${s.surface_ref} · idle ${s.idle_secs}s` +
      (ctx != null ? ` · ctx ${ctx}%` : "") +
      (s.status?.task ? ` · ${s.status.task}` : "");
    items.push({
      id: `node:${sock ?? ""}#${s.surface_id}`,
      title: `점프 → ${label}`,
      subtitle: sub,
      keywords: `jump goto ${role} ${s.surface_ref} ${s.title ?? ""}`,
      action: () => jumpToSurface(s.surface_id, sock),
    });
  }

  // ── (1-b) Ghost owner action: Reset pending-input record (design rev1 recovery row 2 · RG-REV1-m1) ──
  // Only for a seat whose record is above zero. The action reads ONE composer frame first and the confirmation shows exactly
  // that frame; the daemon refuses the reset if anything (input, output, size, a write in flight) moved since it was shown.
  // Accounting only: no key is sent to the pane.
  for (const s of (org.surfaces ?? []).filter((x) => (x.pending_input_bytes ?? 0) > 0 || (x.pending_input_human_bytes ?? 0) > 0)) {
    const label = `${s.role || "(no role)"} · ${s.title ?? s.surface_ref}`;
    items.push({
      id: `act:reset-pending:${sock ?? ""}#${s.surface_id}`,
      title: `Reset pending-input record → ${label}`,
      subtitle: `${s.surface_ref} · pending ${s.pending_input_bytes ?? "?"} B · typed ${s.pending_input_human_bytes ?? "?"} B`,
      keywords: `reset pending input record draft ghost 입력 기록 초기화 ${s.role ?? ""} ${s.surface_ref}`,
      action: () => resetPendingInputRecord(s, label, sock),
    });
  }

  // ── (2) 60% 노드 cycle ──
  // ★WP6-2 — 종전의 `?? 0` 폴백은 자기보고 결측을 0 으로 접어 신고 없는 좌석을 목록에서 조용히 뺐다.
  //   isHotCtx 는 결측=false(판정 불가)이고 실측을 자기보고보다 먼저 본다.
  const hot = (org.surfaces ?? []).filter((s) => isHotCtx(s));
  if (hot.length > 0) {
    items.push({
      id: "act:cycle-60",
      title: `60% 노드 cycle (${hot.length})`,
      subtitle: hot.map((s) => `${s.role}·${pickCtx(s).pct}%`).join(", "),
      keywords: "cycle context 60 hot 컨텍스트 순환",
      action: () => cycleHotNodes(hot, sock),
    });
  }

  // ── (3) 노드 재기동(명령 주입) — role별 처방. 파괴적이므로 confirm. ──
  // ★(0.14.31 · WP-4) 리뷰어도 cso·worker 와 **같은 처방**(launch-agent 경유)으로 통일한다 —
  // 직접 CLI 주입은 역할 미등록·env 미주입 좌석을 만든다(위 LAUNCH_BY_ROLE 주석과 같은 근거).
  const RESTART: Record<string, string> = {
    cso: "cys launch-agent --role cso --agent claude",
    worker: "cys launch-agent --role worker --agent claude",
    "reviewer-gemini": "cys launch-agent --role reviewer-gemini --agent gemini",
    "reviewer-codex": "cys launch-agent --role reviewer-codex --agent codex",
  };
  for (const [role, cmd] of Object.entries(RESTART)) {
    items.push({
      id: `act:restart-${role}`,
      title: `재기동 → ${role}`,
      subtitle: cmd,
      keywords: `restart relaunch reboot 재기동 ${role}`,
      confirm: { title: `${role} 재기동`, body: `${role} 노드에 다음 명령을 주입합니다:\n${cmd}` },
      action: () => restartNode(role, cmd, org.surfaces ?? [], sock),
    });
  }

  // ── (4) feed 승인(가장 오래된 응답 가능 pending Allow) ──
  // ★게이트를 org_status(활성 ws 소켓 집계)에서 **기본 데몬 feed_list** 로 바꿨다 —
  //   feed_reply 가 기본 데몬 고정이므로(src-tauri feed_reply = default_socket()) 게이트와
  //   실행의 소켓이 같아야 한다. 종전엔 부서 ws 를 보고 있는데 본부 항목이 승인됐다.
  // ★대상을 **여기서 확정**해 confirm 본문에 kind·title·request_id 를 적는다(맹목 승인 제거).
  //   조회~실행 사이에 새 항목이 끼어들어도 승인 대상은 여기서 고른 그 항목 하나다.
  // ★데몬 감지 항목은 제외한다 — Allow 가 앱에 닿지 않아(waiter 없음) 사용자를 속이는 버튼이
  //   되기 때문이고, CC 패널이 같은 이유로 이미 Allow 를 없앴다(술어 공유 =
  //   classifyPendingFeed · feedclass.ts). 그 항목의 처리 경로는 패널의 '점프 / 알림 치우기'다.
  // ★W4-B(결함 7): cycle-verify 도 제외한다 — 판정자는 지정 검증자 pane 뿐이고, GUI/팔레트
  //   Allow 는 영수증(resolver) 없는 소모가 되어 cycle 을 안전 중단시킨다(기만 버튼 동일 계급 —
  //   근거는 feedclass.ts 주석). "standard" 만 승인 가능하다.
  const feedPending = ((await invoke("feed_list", { status: "pending" }).catch(() => null)) as
    | { items: FeedItem[] }
    | null)?.items ?? [];
  // feed.list 는 삽입순(handlers.rs items.iter()) → [0] = 가장 오래된.
  const approvable = feedPending.filter(
    (i) => i.status === "pending" && classifyPendingFeed(i) === "standard",
  );
  const oldestApprovable = approvable[0];
  if (oldestApprovable) {
    const rid = oldestApprovable.request_id;
    items.push({
      id: "act:feed-approve",
      title: `feed 승인 (응답 가능 ${approvable.length})`,
      subtitle: `${oldestApprovable.kind} · ${oldestApprovable.title}`,
      keywords: "feed approve allow 승인 피드 대기",
      confirm: {
        title: "feed 승인",
        body:
          `다음 요청 1건을 Allow 합니다(기본 데몬):\n` +
          `· kind: ${oldestApprovable.kind}\n` +
          `· 제목: ${oldestApprovable.title}\n` +
          `· request_id: ${rid}\n` +
          (oldestApprovable.surface_id != null ? `· surface: ${oldestApprovable.surface_id}\n` : "") +
          `\n본문: ${oldestApprovable.body.slice(0, 300)}`,
      },
      action: () => approveFeedItem(rid),
    });
  }

  // ── (4-b) ★R8(WP-2): CEO 승격 대기 해소 — cys-dept PENDING(부트 게이트 보류)의 즉시 경로.
  // ── (4-c) ★D4(v4 · 결정 D4): CEO 승격 재실행(템플릿 전진 적용) — 노출 게이트=ceo_promotion_drift(파일 실측).
  // ★0.15.0 T8(조립 · C11 11.9): CEO 지침 = 생성된 머리말 + 구분선 + 사용자 본부 지침이라 '지침 ≠ 틀'은 정상이다 —
  // 게이트는 승격 상태(RULINGS CB1: .pre-ceo 실재 ∨ 지침에 조립 구분선 — 앱 `ceo_promoted`)인데 지침의 **머리말**이 현행
  // 틀과 다를 때만 열리고(본문 수정은 드리프트 아님), 재실행은 조립된 지침이면 머리말만 다시 조립하고 본문(사용자 본부
  // 지침)은 그대로 둔다. 0.14.x 방식 승격본(0.14 영수증 또는 배포된 0.14.x 머리말 — CG1)이면 승격 전 본부 지침(.pre-ceo)을
  // 본문으로 조립하고 옛 CEO 지침은 사본으로 남긴다(CB3). 종전 '새 템플릿 재적용' = 통째 복사 = 수정 소실.
  // 둘 다 온디맨드 조회(팔레트 열 때만 — 신규 타이머 0)·상호 배타 노출(pending 우선 — 결정
  // 로직은 selfdiag.ceoPaletteEntries 순수 함수에 고정, 회귀 핀 selfdiag.test.ts).
  const [ceoPend, ceoDrift] = await Promise.all([
    invoke("ceo_pending").catch(() => false),
    invoke("ceo_promotion_drift").catch(() => false),
  ]);
  for (const ceoEntry of ceoPaletteEntries({ pending: ceoPend === true, drift: ceoDrift === true })) {
    if (ceoEntry === "pending") {
      // 대기형은 오너 동의 게이트(feed --wait) 경유.
      items.push({
        id: "act:ceo-promote",
        title: "CEO 승격 진행 (대기 중)",
        subtitle: "부서가 존재·base 부트 완료 — 본부 지침을 그대로 둔 조립으로 승격합니다",
        keywords: "ceo promote 승격 pending 대기",
        confirm: { title: "CEO 승격", body: "기본 데몬 master를 CEO로 승격합니다 — CEO 지침은 생성된 머리말에 지금 본부 지침을 그대로 붙인 조립입니다(고친 내용 유지). 가역: 부서를 모두 정리하면 구분선 뒤 본문(본부 지침)으로 되돌립니다." },
        action: async () => {
          try {
            const r = (await invoke("promote_pending_ceo")) as string;
            toast("feed", "CEO 승격 처리", r || "완료");
          } catch (e) {
            toast("health", "CEO 승격 실패", String(e));
          }
        },
      });
    } else {
      // 재실행=approve_ceo_promotion(promote-ceo consented) 재사용 — ★T8: 조립은 현행 틀의 머리말에 지금 본문
      // (사용자 본부 지침)을 붙인다. 사용자가 머리말을 고쳤으면 cys-dept 가 시각 붙인 사본을 먼저 남긴다. .pre-ceo 백업은
      // 보존(가역성 불파괴). 실패는 exit 5 truthful 표시 관례(조립된 지침 + 영수증 확인 실패).
      items.push({
        id: "act:ceo-repromote",
        title: "CEO 승격 재실행 (템플릿 전진 적용)",
        subtitle: "CEO 지침의 머리말이 현행 틀과 다름 — 현행 머리말로 다시 조립합니다(조립된 지침이면 본문은 그대로)",
        keywords: "ceo promote 승격 재실행 템플릿 전진 drift repromote",
        confirm: {
          title: "CEO 승격 재실행",
          body: "현행 CEO_TEMPLATE의 머리말 + 본부 지침으로 다시 조립합니다. 조립된 지침이면 본문(구분선 뒤 — 사용자 본부 지침, 고친 내용 포함)은 그대로이고, 영수증이 빠졌거나 손상됐어도 보류하지 않고 새 조립의 영수증을 씁니다. 지금 머리말을 영수증으로 증명할 수 없으면(고쳤거나 영수증이 없음) 지금 지침 전체를 시각을 붙인 사본으로 먼저 남기고 알림을 띄웁니다. 0.14.x 방식(통째 복사) 승격본으로 확인되면(0.14 영수증 또는 배포된 0.14.x 머리말) 승격 전 본부 지침(.pre-ceo — 없으면 옛 지침의 구분선 뒤 본문)을 본문으로 조립하고, 옛 CEO 지침이 배포 틀과 다르면 통째로 사본을 남기고 알림을 띄웁니다. 부서를 모두 정리하면 그 본문으로 되돌립니다.",
        },
        action: async () => {
          try {
            const r = (await invoke("approve_ceo_promotion")) as string;
            toast("watchdog", "✅ CEO 승격 재실행 완료", r || "현행 머리말로 다시 조립했습니다.");
          } catch (e) {
            toast("health", "CEO 승격 재실행 실패", String(e));
          }
        },
      });
    }
  }

  // Resolve the active workspace only when the action is selected.
  items.push({
    id: "act:repair-revert-last",
    title: "직전 수리 되돌리기",
    subtitle: "선택한 부서와 직전 수리의 변경 내용을 먼저 확인합니다.",
    keywords: "repair revert 수리 되돌리기 직전 스스로 해결 롤백",
    action: revertSelected,
  });

  // ── (5) 빌트인 webview 액션(정적) ──
  items.push(
    { id: "act:new-tab", title: "새 탭", keywords: "new tab 탭", action: () => actionNew() },
    { id: "act:split-row", title: "가로 분할", keywords: "split row 분할", action: () => actionSplit("row") },
    { id: "act:split-col", title: "세로 분할", keywords: "split col 분할", action: () => actionSplit("col") },
    { id: "act:close", title: "패널 닫기", keywords: "close 닫기", action: () => actionClose() },
    { id: "act:equalize", title: "역할별 정렬 (대표 1/3)", keywords: "equalize 균등 정렬 layout 대표", action: () => actionEqualize() },
    { id: "act:cc", title: "Control Center 토글", keywords: "control center dashboard 대시보드", action: () => setCcOpen(!ccOpen) },
    { id: "act:feed-panel", title: "승인 Feed 탭 열기", keywords: "feed panel 피드 패널 승인 control center", action: () => openFeed() },
    // ★U17: 전문가용 칸 버튼과 **같은 흐름**(확인 창 1회·재진입 가드·started/리셋 가드). 종전에는 확인·가드 없이
    //   `void addDeptWorkspace()` 로 실패(상한 exit 8 등)까지 삼켰다(조사 F1) — 이제 run() 의 try/catch 가 받는다.
    { id: "act:dept", title: "팀 직접 만들기 (전문가용)", subtitle: "독립 부서장·전용 데몬 — 만들기 전에 확인 창이 한 번 뜹니다", keywords: "dept team workspace 부서 팀 부서장 master 만들기 전문가 expert 부서 워크스페이스 추가 ＋부서 +부서", action: async () => { await openTeamCreateFlow({ anchor: null }); } },
  );
  return items;
}

let paletteOpen = false;
// 팔레트 모달 렌더 + 키보드. 패턴=showCtxMenu(window capture + 닫을 때 removeEventListener) + confirmModal 합성.
async function openPalette() {
  if (paletteOpen) return;
  paletteOpen = true;
  const all = await buildPaletteItems(); // 데몬 1콜
  let filtered = filterPalette(all, "");
  let sel = 0;

  const ov = document.createElement("div");
  ov.className = "palette-overlay";
  ov.innerHTML = `<div class="palette"><input class="palette-input" placeholder="노드·역할·액션 검색…" /><div class="palette-list"></div></div>`;
  const input = ov.querySelector(".palette-input") as HTMLInputElement;
  const list = ov.querySelector(".palette-list") as HTMLElement;

  const close = () => {
    paletteOpen = false;
    ov.remove();
    window.removeEventListener("keydown", onKey, true);
  };
  const renderRows = () => {
    list.innerHTML = "";
    filtered.slice(0, 50).forEach((it, i) => {
      const row = document.createElement("div");
      row.className = "palette-item" + (i === sel ? " sel" : "");
      const t = document.createElement("div");
      t.className = "pi-title";
      t.textContent = it.title; // textContent — XSS 가드(쿼리·노드 title)
      row.appendChild(t);
      if (it.subtitle) {
        const s = document.createElement("div");
        s.className = "pi-sub";
        s.textContent = it.subtitle;
        row.appendChild(s);
      }
      row.addEventListener("mousedown", (e) => {
        e.preventDefault();
        run(it);
      });
      list.appendChild(row);
    });
  };
  const run = async (it: PaletteItem) => {
    // 액션 전에 팔레트를 먼저 닫는다(UX). ★(2026-09-23) 종전 이유였던 "confirm 모달(z 1000)이 팔레트(z 1600)
    // 아래로 가려짐"은 층서로 풀렸다 — 확인 창(var(--z-modal))은 팔레트·CC 패널 둘 다의 위다(stacking.test.ts).
    // 이 닫기는 팔레트만 닫고 CC 패널은 그대로 두었으므로, 그 우회로는 CC 를 연 채 부른 확인 창을 지키지 못했다.
    close();
    if (it.confirm && !(await confirmModal(it.confirm.title, it.confirm.body))) return;
    // ★(0.14.39 · 적대 major ②ⓑ) 액션의 무음 실패 금지 — 종전에는 이 await 가 감싸이지 않아
    //   어떤 팔레트 액션이든 실패가 unhandled rejection 으로 사라졌다. 자기 오류를 스스로
    //   토스트로 내는 액션(restartNode)은 여기까지 오지 않으므로 이중 토스트가 되지 않는다.
    try {
      await it.action();
    } catch (e) {
      toast("feed", "액션 실패", restartInvokeFailureReason(e));
    }
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.isComposing || e.keyCode === 229) return; // 07: IME 조합 중 Enter가 액션 오발화 방지(적대검증 교정)
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      sel = Math.min(sel + 1, filtered.length - 1);
      renderRows();
      list.children[sel]?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      sel = Math.max(sel - 1, 0);
      renderRows();
      list.children[sel]?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (filtered[sel]) run(filtered[sel]);
    }
  };
  input.addEventListener("input", () => {
    filtered = filterPalette(all, input.value);
    sel = 0;
    renderRows();
  });
  ov.addEventListener("mousedown", (e) => {
    if (e.target === ov) close();
  });
  window.addEventListener("keydown", onKey, true); // capture — xterm/모달 위에서 화살표/Enter 가로채기
  document.body.appendChild(ov);
  renderRows();
  input.focus();
}

// ★(2026-09-23 · 팀 제안 확인 창 무반응) 층서 관계의 **코드 쪽 짝**(§5-4) — 확인 창은 열린 패널 위에 뜬다.
//   사건: 승인 Feed 카드(Control Center 패널 안)에서 연 확인 창이 패널(z 1500) 뒤(z 1000)에 깔려 '무반응'으로
//   보였다. 층서는 이제 style.css 토큰 표(--z-modal > --z-palette > --z-cc-panel)가 정하고 stacking.test.ts 가
//   관계로 못박는다 — 평시에는 이 함수가 아무것도 바꾸지 않는다. 이 함수는 그 표가 훗날 어긋나도(새 패널을 확인
//   창보다 높게 올린 경우 · 토큰 오타로 z-index 가 auto 로 떨어진 경우) 확인 창이 **조용히** 뒤에 깔리지 않게 하는
//   마지막 방어다. 숫자를 코드에 다시 적지 않는다: 계산된 값끼리 비교해 지금 열린 패널 중 같거나 높은 층이 있으면
//   확인 창을 그 위로 한 칸 올린다. 패널은 닫지 않는다(사용자가 보던 카드·문맥을 잃지 않게). 판정이 던지면 표의
//   층서를 그대로 쓴다(종전 동작).
const OPEN_PANEL_SELECTOR = "#cc-panel, .palette-overlay";
function keepModalAboveOpenPanels(ov: HTMLElement): void {
  try {
    const own = parseInt(getComputedStyle(ov).zIndex, 10); // "auto"(토큰 해석 실패) = NaN → 어떤 패널보다도 낮다고 본다
    let highest = -Infinity;
    for (const p of document.querySelectorAll<HTMLElement>(OPEN_PANEL_SELECTOR)) {
      const cs = getComputedStyle(p);
      if (cs.display === "none") continue; // 닫힌 패널([hidden])은 관계 밖
      const z = parseInt(cs.zIndex, 10);
      if (Number.isFinite(z)) highest = Math.max(highest, z);
    }
    if (highest > -Infinity && !(own > highest)) ov.style.zIndex = String(highest + 1);
  } catch {
    /* 판정 실패 — 토큰 표의 층서를 그대로 쓴다 */
  }
}

// ★(2026-09-23) §5-3 토스트 회피의 **폴백 표지** — style.css 의 `body:has(.modal-overlay) #toasts` 를 못 읽는
//   WebView 에서도 같은 결과가 나게 body.modal-open 을 건다. 판정은 DOM 존재로만 한다(modalguard.ts 와 같은 원칙
//   — 별도 계수·플래그가 꼬여 표지가 영영 남는 고착을 구조적으로 없앤다): .modal-overlay 가 하나라도 떠 있으면
//   켜고, 없으면 끈다. confirmModal 은 열고 닫을 때 직접 부르고(약속이 풀리기 전에 표지가 맞다), 그 밖의 창
//   (입력·업데이트 창 — 전부 .modal-overlay)은 아래 관찰자가 body 직계 자식의 증감으로 따른다.
function syncModalOpenClass(): void {
  document.body.classList.toggle("modal-open", document.querySelector(".modal-overlay") != null);
  // ★(0.14.42 리뷰 F2) 확인 창(.confirm-overlay) 밖의 창이 떠 있으면 토스트를 창 밑으로 — 위쪽 조작부(닫기 ×·입력칸)
  //   클릭 가로채기 방지. 같은 DOM 존재 판정이다(style.css `body:has(.modal-overlay:not(.confirm-overlay))` 의 폴백).
  document.body.classList.toggle("toast-under-modal", document.querySelector(".modal-overlay:not(.confirm-overlay)") != null);
}
try {
  new MutationObserver(syncModalOpenClass).observe(document.body, { childList: true });
} catch {
  /* 관찰자 없음 — :has() 규칙과 confirmModal 의 직접 호출이 남는다 */
}

// ★확인 버튼 라벨 매개변수화(오너 2026-07-15 실보고): 업데이트 창용 "설치" 하드코딩이 모든
// 확인 창에 노출(완전 삭제 창의 확인 버튼이 "설치"로 표시). 호출부가 동작 동사를 지정한다.
/// `noLabel` — 거절 버튼 라벨(기본 "아니오"). 완료 보고형 모달에서 "아니오"는 의미가 어긋나
/// "나중에" 처럼 상황에 맞는 말이 필요하다(P0-4 시뮬레이션 지적). 본문은 길어질 수 있어 스크롤한다.
function confirmModal(
  title: string,
  body: string,
  yesLabel = "확인",
  noLabel = "아니오",
): Promise<boolean> {
  return new Promise((resolve) => {
    const ov = document.createElement("div");
    // .confirm-overlay = 토스트가 위에 머무는 유일한 창(본문 + 아래 버튼 줄 — style.css §5-3 회피가 지키는 모양).
    ov.className = "modal-overlay confirm-overlay";
    ov.innerHTML =
      `<div class="modal"><h3></h3><p style="white-space:pre-wrap;max-height:52vh;overflow-y:auto"></p>` +
      `<div class="modal-btns"><button class="modal-no"></button>` +
      `<button class="modal-yes"></button></div></div>`;
    (ov.querySelector("h3") as HTMLElement).textContent = title;
    (ov.querySelector("p") as HTMLElement).textContent = body;
    (ov.querySelector(".modal-yes") as HTMLElement).textContent = yesLabel;
    (ov.querySelector(".modal-no") as HTMLElement).textContent = noLabel;
    const done = (v: boolean) => {
      ov.remove();
      syncModalOpenClass(); // 떼어 낸 뒤 — 다른 창이 아직 떠 있으면 표지는 켜진 채 남는다
      resolve(v);
    };
    ov.querySelector(".modal-yes")!.addEventListener("click", () => done(true));
    ov.querySelector(".modal-no")!.addEventListener("click", () => done(false));
    ov.addEventListener("click", (e) => {
      if (e.target === ov) done(false);
    });
    document.body.appendChild(ov);
    // ★(2026-09-23 · 팀 제안 확인 창 무반응) 붙인 직후 두 가지를 맞춘다 — ①열린 패널과의 층 관계(표가 어긋나도
    //   뒤에 깔리지 않게) ②토스트 회피 폴백 표지(body.modal-open). 근거는 두 함수 머리말.
    keepModalAboveOpenPanels(ov);
    syncModalOpenClass();
    // ★(MINOR-7 · 9R) 포커스를 **모달 안으로** 옮긴다.
    //
    // 오버레이(.modal-overlay · position:fixed·inset:0)는 **마우스만** 가린다. 이 줄이 없으면
    // 포커스는 확인 창을 띄운 그 버튼에 그대로 남고(전역 키 핸들러도 수식키 없는 입력은 흘려보낸다
    // — 이 파일 말미 `if (!mod) return`), 키보드 사용자가 Enter/Space 를 누르면 확인 창이 떠 있는
    // 채로 같은 핸들러에 **다시** 들어간다: 확인 창 2개 → 둘 다 승인하면 같은 비가역 커맨드가
    // 두 번 나가고 관리자 승인 프롬프트도 둘이 뜬다.
    //
    // 호출부의 재진입 가드(버튼 disabled)와 **이중 방어**다. 그쪽은 버튼 하나를 지키고 이쪽은
    // confirmModal 을 쓰는 **모든 자리**를 한 번에 지킨다 — 같은 가드를 자리마다 따로 두는 것이
    // 이 라운드들에서 반복된 어긋남의 형태였다.
    //
    // 기본 포커스는 **취소** 쪽이다: 무심코 친 Enter 가 파괴적 행위를 승인하지 않게(안전한 쪽으로
    // 틀린다). 그리고 이 줄은 확인 창을 **키보드만으로도** 조작 가능하게 만든다 — 예전에는 Tab 을
    // 여러 번 눌러 모달까지 들어가야 했다.
    (ov.querySelector(".modal-no") as HTMLElement).focus();
  });
}

/// D6 제품 모드 입력 모달 (WKWebView prompt 회피·순수 DOM) — 본문 원고/주제 붙여넣기. resolve(text|null).
/// HITL 미리보기·신뢰선 라벨 보존(게이트 건너뛰기 금지). 빈 입력·취소는 null.
function inputModal(title: string, label: string, placeholder: string): Promise<string | null> {
  return new Promise((resolve) => {
    const ov = document.createElement("div");
    ov.className = "modal-overlay";
    ov.innerHTML =
      `<div class="modal"><h3></h3><p class="modal-label"></p>` +
      `<textarea class="modal-input" rows="8"></textarea>` +
      `<div class="modal-trust">⚠ 산출물은 "AI 보조 생성 · 오너 검수 전"입니다. 외부 공유 전 검수를 받으세요.</div>` +
      `<div class="modal-btns"><button class="modal-no">취소</button>` +
      `<button class="modal-yes">진행</button></div></div>`;
    (ov.querySelector("h3") as HTMLElement).textContent = title;
    (ov.querySelector(".modal-label") as HTMLElement).textContent = label;
    const ta = ov.querySelector(".modal-input") as HTMLTextAreaElement;
    ta.placeholder = placeholder;
    const done = (v: string | null) => {
      ov.remove();
      resolve(v);
    };
    ov.querySelector(".modal-yes")!.addEventListener("click", () => done(ta.value.trim() || null));
    ov.querySelector(".modal-no")!.addEventListener("click", () => done(null));
    ov.addEventListener("click", (e) => {
      if (e.target === ov) done(null);
    });
    document.body.appendChild(ov);
    setTimeout(() => ta.focus(), 50);
  });
}

// 다중 필드 HITL 모달 — 카탈로그 entry.fields([{key,label,placeholder,multiline}])를 각 입력으로 렌더.
// 결과는 "key: value" 줄들로 합쳐 기존 userInput 자리에 사용(빈 필드 생략). 취소·전부 빈값=null.
function fieldsModal(title: string, label: string, fields: any[]): Promise<string | null> {
  return new Promise((resolve) => {
    const ov = document.createElement("div");
    ov.className = "modal-overlay";
    const rows = fields
      .map((f, i) => {
        const ph = ccEsc(String(f.placeholder ?? ""));
        const lb = ccEsc(String(f.label ?? f.key ?? ""));
        const inp = f.multiline
          ? `<textarea class="modal-input cc-field" data-i="${i}" rows="4" placeholder="${ph}"></textarea>`
          : `<input class="modal-input cc-field" data-i="${i}" type="text" placeholder="${ph}" style="min-height:auto" />`;
        return `<p class="modal-label">${lb}</p>${inp}`;
      })
      .join("");
    ov.innerHTML =
      `<div class="modal"><h3></h3><p class="modal-label modal-head"></p>${rows}` +
      `<div class="modal-trust">⚠ 산출물은 "AI 보조 생성 · 오너 검수 전"입니다. 외부 공유 전 검수를 받으세요.</div>` +
      `<div class="modal-btns"><button class="modal-no">취소</button>` +
      `<button class="modal-yes">진행</button></div></div>`;
    (ov.querySelector("h3") as HTMLElement).textContent = title;
    (ov.querySelector(".modal-head") as HTMLElement).textContent = label;
    const done = (v: string | null) => {
      ov.remove();
      resolve(v);
    };
    ov.querySelector(".modal-yes")!.addEventListener("click", () => {
      const parts: string[] = [];
      ov.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>(".cc-field").forEach((el) => {
        const f = fields[Number(el.dataset.i)];
        const val = el.value.trim();
        if (val) parts.push(`${f.key ?? f.label ?? "field"}: ${val}`);
      });
      done(parts.length ? parts.join("\n") : null);
    });
    ov.querySelector(".modal-no")!.addEventListener("click", () => done(null));
    ov.addEventListener("click", (e) => {
      if (e.target === ov) done(null);
    });
    document.body.appendChild(ov);
    setTimeout(() => (ov.querySelector(".cc-field") as HTMLElement | null)?.focus(), 50);
  });
}

// ★기능2: 부서 완전 폐역 확인 — 부서명 타이핑 일치 시에만 "완전 삭제" 활성. 크기·최종 mtime·CEO 강등·
// 격리 복구를 정직 고지한다(비가역처럼 보이나 실제는 격리 보관이고, ★S8 이후 **스스로 소거되지 않는다**
// — 오도 금지: 자동 소거를 약속하면 그것이 거짓이 된다). teardown-only 인
// 기존 탭 삭제(2-click 대체 close)와 별개 경로. resolve(true)=진행.
function purgeConfirmModal(
  name: string,
  info: { sizeHuman: string; mtime: string; isLast: boolean; exists: boolean },
  cardName = "",
): Promise<boolean> {
  return new Promise((resolve) => {
    // ★S1 M4(RULING-S1-PRODUCT-04): 카드 이름(주인이 고쳐 사이드바에서 보는 이름)이 등록 이름(name)과 다르면 창은 부서를 카드
    //   이름으로 먼저 부르고 등록 이름을 그 옆에 둔다 — 같으면 종전처럼 한 번. 입력할 이름·판정·지우는 대상은 그대로 name 이다.
    const other = cardName !== "" && cardName !== name;
    const ov = document.createElement("div");
    ov.className = "modal-overlay";
    const notice = [
      info.exists
        ? `대화기억(state) 크기 ${info.sizeHuman} · 최종 수정 ${info.mtime}`
        : "대화기억(state) 디렉토리 없음(격리 대상 없음)",
      // ★D2a(purge-safety 2026-07-16): 작업 폴더(cwd)는 격리하지 않는다 — 전 부서 cwd=$HOME(공유)
      // 현실에서 "작업물 격리" 고지는 홈 격리 약속이 되는 오도였다. GUI는 --purge-workdir 미요청.
      "삭제되는 것: 부서 데몬 종료 + 대화기억·pack 격리 + 재시작 부활 영구 차단(묘비 존치). 작업 폴더(cwd)는 보존됩니다.",
      info.isLast ? "⚠ 이 부서가 마지막입니다 — 삭제 시 CEO가 표준 master로 강등됩니다." : "",
      "복구: 즉시 삭제가 아니라 ~/.local/state/cys-trash/ 로 격리 보관되어 되돌릴 수 있습니다. " + TRASH_KEEP_NOTICE,
      other
        ? `계속하려면 아래에 카드 "${cardName}" 의 등록 이름 "${name}" 을 정확히 입력하세요(카드 이름이 아니라 등록 이름입니다).`
        : `계속하려면 아래에 부서명 "${name}" 을 정확히 입력하세요.`,
    ]
      .filter(Boolean)
      .join("\n\n");
    ov.innerHTML =
      `<div class="modal"><h3></h3><p class="modal-label" style="white-space:pre-wrap"></p>` +
      `<input class="modal-input" type="text" />` +
      `<div class="modal-hint" aria-live="polite"></div>` +
      `<div class="modal-btns"><button class="modal-no">취소</button>` +
      `<button class="modal-yes" disabled>완전 삭제</button></div></div>`;
    (ov.querySelector("h3") as HTMLElement).textContent = other
      ? `부서 "${cardName}" (등록 이름 "${name}") 완전 삭제(부활 차단)`
      : `부서 "${name}" 완전 삭제(부활 차단)`;
    (ov.querySelector(".modal-label") as HTMLElement).textContent = notice;
    const inp = ov.querySelector(".modal-input") as HTMLInputElement;
    const yes = ov.querySelector(".modal-yes") as HTMLButtonElement;
    const hint = ov.querySelector(".modal-hint") as HTMLElement;
    // ★D3b(purge-safety 2026-07-16): macOS 자동 대문자화가 소문자 입력을 재교정해 정확 재입력조차
    // 불일치가 되던 실사고 차단 — 확인 입력엔 자동 교정 3종을 끈다(계약=PURGE_INPUT_GUARDS).
    for (const [k, v] of PURGE_INPUT_GUARDS) inp.setAttribute(k, v);
    inp.placeholder = name;
    inp.addEventListener("input", () => {
      // ★D3c: 불일치는 침묵이 아니라 사유를 말한다(비활성 버튼 무반응 오인 방지).
      yes.disabled = !purgeNameMatches(inp.value, name);
      hint.textContent = purgeMismatchHint(inp.value, name);
    });
    let onKey: ((e: KeyboardEvent) => void) | null = null;
    const done = (v: boolean) => {
      if (onKey) document.removeEventListener("keydown", onKey, true);
      ov.remove();
      resolve(v);
    };
    // Esc = 취소. 파괴적 다이얼로그가 "닫히지 않는 창"으로 보이지 않게(초보 시뮬레이션 지적).
    onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        done(false);
      }
    };
    document.addEventListener("keydown", onKey, true);
    yes.addEventListener("click", () => {
      if (!yes.disabled) done(true);
    });
    ov.querySelector(".modal-no")!.addEventListener("click", () => done(false));
    ov.addEventListener("click", (e) => {
      if (e.target === ov) done(false);
    });
    document.body.appendChild(ov);
    setTimeout(() => inp.focus(), 50);
  });
}

// ★기능2: 부서 완전 폐역 실행 — 프리뷰(크기·mtime·마지막여부) 조회 → 타이핑 확인 → purge → 탭 제거.
// 기존 close(2-click 대체) 경로와 별개: 이건 대화기억까지 격리하고 부활을 영구 차단한다(javis_org destroy).
async function purgeDept(ws: Workspace) {
  const socket = ws.socket;
  if (!socket) return;
  // ★[F3] 데몬 교대(restart)·완전 초기화가 진행/완료 상태면 같은 부서 데몬 경합을 피해 거부·안내.
  if (daemonActionBlocked()) return;
  let info: {
    name?: string;
    size_bytes?: number;
    mtime_secs?: number;
    is_last?: boolean;
    exists?: boolean;
  } = {};
  try {
    info = (await invoke("dept_purge_preview_by_socket", { socket })) as typeof info;
  } catch (e) {
    toast("watchdog", "삭제 프리뷰 실패", `${e} — 삭제를 중단합니다. 다시 시도해 주세요.`);
    return;
  }
  const nm = info.name || ws.name || UNTITLED;
  const bytes = Number(info.size_bytes || 0);
  const sizeHuman =
    bytes >= 1e9
      ? (bytes / 1e9).toFixed(1) + " GB"
      : bytes >= 1e6
        ? (bytes / 1e6).toFixed(1) + " MB"
        : bytes >= 1e3
          ? (bytes / 1e3).toFixed(1) + " KB"
          : bytes + " B";
  const mtime = info.mtime_secs ? new Date(info.mtime_secs * 1000).toLocaleString() : "?";
  // ★S1 M4: 셋째 인자 = 카드 이름(창이 부르는 이름일 뿐) — 입력할 이름(nm)과 지우는 대상(socket)은 그대로다.
  const ok = await purgeConfirmModal(nm, {
    sizeHuman,
    mtime,
    isLast: !!info.is_last,
    exists: !!info.exists,
  }, ws.name);
  if (!ok) return;
  // ★[F3-R TOCTOU] 진입 가드는 모달 '전'이라, 부서명 타이핑 모달이 열려 있던 수초간 checkVersionSkew
  // 타이머/수동 restart가 rotatingDaemon을 잡았을 수 있다. 모달 확인 직후·집행 직전에 재확인한다.
  if (rotatingDaemon) {
    toast("feed", "작업 진행 중", "데몬 재시작이 진행 중입니다 — 잠시 후 다시 시도하세요.");
    return;
  }
  // ★[F3] 데몬 폐역 구간 동안 restart를 배제(manualRestartAllDaemons·checkVersionSkew가 purgingDept 존중).
  purgingDept = true;
  try {
    // ★D2b(purge-safety 2026-07-16): 실패는 8초 자동소멸 toast가 아니라 sticky — 실사고에서 사용자가
    // 실패 사실 자체를 인지하지 못했다("눌러도 무반응"). 재시도 진입 시 이전 실패는 갱신/해소된다.
    const failId = `purge-fail-${socket}`;
    try {
      await invoke("purge_dept_daemon_by_socket", { socket });
    } catch (e) {
      stickyToast(failId, "watchdog", "부서 완전 삭제 실패", `${nm}: ${e} — 삭제되지 않았습니다.`);
      return;
    }
    void requestApprovalRefresh(ccOpen && ccTab === "feed", true).done;
    dismissToast(failId);
    toast("watchdog", "부서 완전 삭제 완료", `${nm} — 대화기억은 격리 보관(복구 가능)·재시작 부활 차단.`);
    // Purge itself confirmed removal. No close RPC to the already stopped daemon.
    for (const sid of collectSids(ws.tree)) {
      detachPane(sid, socket);
    }
    const seats = seatTabsOf(socket); // ★P17: the department's seat tabs end with it (its daemon is gone)
    for (const t of seats) for (const sid of collectSids(t.tree)) detachPane(sid, socket);
    const i = workspaces.indexOf(ws);
    if (i < 0) {
      render();
      return;
    }
    workspaces.splice(i, 1);
    if (i < activeWs) activeWs -= 1;
    dropSeatTabs(seats);
    if (workspaces.length === 0) {
      await addWorkspace();
    } else {
      activeWs = Math.min(activeWs, workspaces.length - 1);
    }
    render();
  } finally {
    purgingDept = false;
  }
}

// ★완전 초기화(팩토리 리셋) 확인 — 고정 문구 타이핑 일치 시에만 활성(resetconfirm.ts 순수 판정).
// purgeConfirmModal 규약 계승: textContent 주입(XSS-safe)·자동교정 차단·불일치 사유 표시·정직 고지.
function factoryResetConfirmModal(info: ResetPreview): Promise<boolean> {
  return new Promise((resolve) => {
    const ov = document.createElement("div");
    ov.className = "modal-overlay";
    ov.innerHTML =
      `<div class="modal"><h3></h3>` +
      // 고지문이 길어졌으므로(경로·강조·안내) 본문만 스크롤시킨다 — 확인 입력·버튼은 항상 보인다.
      `<p class="modal-label" style="white-space:pre-wrap;max-height:46vh;overflow-y:auto"></p>` +
      `<input class="modal-input" type="text" />` +
      `<div class="modal-hint" aria-live="polite"></div>` +
      `<div class="modal-btns"><button class="modal-no">취소</button>` +
      `<button class="modal-yes" disabled>완전 초기화</button></div></div>`;
    (ov.querySelector("h3") as HTMLElement).textContent = "완전 초기화(팩토리 리셋) — 설치 초기 상태로";
    (ov.querySelector(".modal-label") as HTMLElement).textContent = resetNoticeLines(info).join("\n\n");
    const inp = ov.querySelector(".modal-input") as HTMLInputElement;
    const yes = ov.querySelector(".modal-yes") as HTMLButtonElement;
    const hint = ov.querySelector(".modal-hint") as HTMLElement;
    for (const [k, v] of PURGE_INPUT_GUARDS) inp.setAttribute(k, v);
    inp.placeholder = RESET_PHRASE;
    inp.addEventListener("input", () => {
      yes.disabled = !resetPhraseMatches(inp.value);
      hint.textContent = resetMismatchHint(inp.value);
    });
    const done = (v: boolean) => {
      ov.remove();
      resolve(v);
    };
    yes.addEventListener("click", () => {
      if (!yes.disabled) done(true);
    });
    ov.querySelector(".modal-no")!.addEventListener("click", () => done(false));
    ov.addEventListener("click", (e) => {
      if (e.target === ov) done(false);
    });
    document.body.appendChild(ov);
    setTimeout(() => inp.focus(), 50);
  });
}

// ★CEO 조건 (나): 부팅 관문에 걸린 초기화 안내 — '고장'이 아니라 '잠시 후 다시'로 읽혀야 한다
// (툴바 진입 관문 · 실행 직전 재조회 공용).
function toastResetGateWait() {
  toast(
    "feed",
    "⏳ 앱 시작을 마무리하는 중입니다",
    "레이아웃·조직 복원 같은 시작 작업이 끝나면 완전 초기화를 쓸 수 있습니다 — 잠시 후 다시 눌러 주세요.",
  );
}

// ★완전 초기화 실행 — 프리뷰(쓰기 0) → 문구 확인 → factory_reset_execute(코어=cys::factory_reset:
// 데몬 전멸 하드 게이트 → cys-trash 격리+manifest → 훅·스킬링크 해제) → 종료 안내.
// 완료 후 데몬이 없으므로 앱은 반쪽 상태 — 곧장 종료를 권한다(재실행 시 설치 온보딩).
// ★W-2 결정 A(2026-09-11): 이 함수가 완전 초기화의 **유일한** 실행 경로다 — 문구 타이핑 확인(첫 줄에 세션·
// 부서 수 고지)을 건너뛰는 옵션은 없다(재설치 심문이 쓰던 '사전 동의로 확인 생략' 옵션 폐기). 그리고 부팅과 겹치면 열지 않는다
// (resetGateVerdict): start() 의 복원 구간이나 백엔드 부팅 작업(데몬 기동·온보딩·업데이트 반영·조직 복원)이
// 남아 있으면 안내만 하고 돌아간다. 백엔드 factory_reset_execute 도 같은 부팅 관문으로 한 번 더 거부한다.
// 관문은 fail-open(부팅 작업이 멈춰도 10분 뒤 개방)이라 이 버튼이 영구히 잠기지 않는다(CEO 조건 가).
async function factoryResetFlow() {
  if (daemonActionBlocked()) return;
  const gate = resetGateVerdict(await resetGateInput());
  if (gate !== "go") {
    toastResetGateWait();
    return;
  }
  let info: {
    quarantine_count?: number;
    total_bytes?: number;
    trash_dir?: string;
    quarantine?: { path: string; label: string; size_bytes: number; outside_state?: boolean }[];
    kept?: { path: string; label: string }[];
    strip_profiles?: number;
    report_only?: string[];
    live_sessions?: number;
    dept_count?: number;
    trash_root_ready?: boolean;
    trash_root_error?: string | null;
    interrupted_prior?: string[];
  } = {};
  // ★P0-2: 프리뷰는 전 트리 재귀 stat 이라 수 초 걸린다 — 무피드백이면 "버튼이 안 눌렸다"로
  // 보여 재클릭을 부른다(백엔드는 spawn_blocking 이라 창은 굳지 않는다).
  stickyToast("reset-preview", "feed", "⟲ 격리 대상 계산 중", "무엇이 지워지는지 확인하는 중…");
  try {
    info = (await invoke("factory_reset_preview", {})) as typeof info;
  } catch (e) {
    dismissToast("reset-preview");
    toast("watchdog", "초기화 프리뷰 실패", `${e} — 초기화를 중단합니다. 다시 시도해 주세요.`);
    return;
  }
  dismissToast("reset-preview");
  // ★P0-6: 격리 폴더를 못 쓰는 상태면 **모달을 띄우지 않고** 사전 거부한다(데몬 무접촉).
  if (info.trash_root_ready === false) {
    toast(
      "watchdog",
      "초기화를 시작할 수 없습니다",
      `${info.trash_root_error ?? "격리 폴더를 쓸 수 없습니다"} — 해결한 뒤 다시 시도하세요.`,
    );
    return;
  }
  const preview: ResetPreview = {
    quarantineCount: info.quarantine_count ?? 0,
    totalBytes: Number(info.total_bytes ?? 0),
    keptCount: (info.kept ?? []).length,
    stripProfiles: info.strip_profiles ?? 0,
    trashDir: info.trash_dir ?? "~/.local/state/cys-trash",
    items: info.quarantine ?? [],
    reportOnly: info.report_only ?? [],
    liveSessions: info.live_sessions ?? 0,
    deptCount: info.dept_count ?? 0,
    interruptedPrior: info.interrupted_prior ?? [],
  };
  const ok = await factoryResetConfirmModal(preview);
  if (!ok) return;
  // TOCTOU 재확인(purgeDept와 동일 근거): 모달이 열려 있던 동안 restart/purge가 시작됐을 수 있다.
  if (rotatingDaemon || purgingDept) {
    toast("feed", "작업 진행 중", "데몬 재시작 또는 부서 삭제가 진행 중입니다 — 잠시 후 다시 시도하세요.");
    return;
  }
  // ★W-3-b(reviewer-codex R3-M1): 실행 직전에 부팅 관문을 **다시 조회**한다 — 확인 창이 떠 있던 동안 복원·부팅 상태가
  // 바뀌었을 수 있다(확인 창을 연 시점의 판정을 재사용하지 않는다). 백엔드 factory_reset_execute 도 같은 관문을 한 번 더 본다.
  if (resetGateVerdict(await resetGateInput()) !== "go") {
    toastResetGateWait();
    return;
  }
  factoryResetting = true;
  const failId = "reset-fail";
  try {
    stickyToast("factory-reset", "watchdog", "⟲ 완전 초기화 중", "데몬 정지·격리 진행 중… 앱을 닫지 마세요.");
    let rep: ResetResult;
    try {
      // purgeLicense/purgeLocal=false — 라이선스와 직접 만든 오버레이(~/.cys/local)는 보존이 기본이다
      // (CLI 는 --purge-license·--purge-local 로 선택 격리 가능·모달 고지문과 동일 계약).
      rep = (await invoke("factory_reset_execute", { purgeLicense: false, purgeLocal: false })) as typeof rep;
    } catch (e) {
      dismissToast("factory-reset");
      // ★CEO 조건 (나): 부팅 관문 거부(확인 창과 실행 사이에 시작 작업이 끼어든 드문 경우)는 실패가 아니다 —
      // 아무것도 바꾸지 않았으므로 '잠시 후 다시' 안내로 띄운다.
      if (isBootGateRefusal(e)) {
        toast("feed", "⏳ 앱 시작을 마무리하는 중입니다", String(e));
        return;
      }
      stickyToast(failId, "watchdog", "완전 초기화 실패", `${e} — 아무것도(또는 일부만) 변경되지 않았을 수 있습니다. 재시도하거나 cys factory-reset --plan 으로 상태를 확인하세요.`);
      return;
    }
    dismissToast("factory-reset");
    // ★A6(성찰 확정): 여기부터 이 앱 프로세스는 되돌릴 수 없는 반쪽 상태다(데몬·pack·훅 부재).
    // 부분 실패든 성공이든 **격리가 시작된 이상** 데몬 소생 경로를 영구 차단한다(래치는 해제되지 않는다).
    resetCompleted = true;
    // ★P0-4: 실패·부활은 토스트(60초 수명)로만 알리면 완료 모달 뒤에 가려지고 앱을 끄면
    // 영영 사라진다. **모달 제목·본문 자체**가 결과에서 파생되도록 하고(정면 노출),
    // 디스크의 REPORT.txt 경로를 함께 안내한다. 토스트는 보조로만 남긴다.
    if (rep.ok === false) {
      const fails = (rep.failed ?? []).map((f) => `${f.path}: ${f.error}`).join("\n");
      stickyToast(failId, "watchdog", "완전 초기화 부분 실패", `일부 항목이 이동되지 않았습니다:\n${fails}\n격리 보관함: ${rep.trash_dir ?? ""}`);
    } else {
      dismissToast(failId);
    }
    if (rep.revived_warning) {
      stickyToast("reset-revived", "health", "⚠ 초기화 중 데몬 부활", rep.revived_warning);
    }
    // ★P1-2: "되돌릴 수 있습니다"를 실제로 손에 쥐여 준다 — 격리 폴더를 파일 관리자로 연다.
    // 초보가 터미널 없이도 무엇이 보관됐는지(REPORT.txt 포함) 눈으로 확인할 수 있는 유일한 경로.
    if (rep.trash_dir) {
      toast(
        "feed",
        "격리 보관함",
        `${rep.trash_dir} — 클릭하면 폴더를 엽니다(REPORT.txt 에 요약, --undo 로 복구).`,
        () => void invoke("reveal_path", { path: rep.trash_dir }).catch(() => {}),
      );
    }
    const quit = await confirmModal(resetResultTitle(rep), resetResultBody(rep), "앱 종료", "나중에");
    if (quit) {
      // ★P1-3: 화면 저장값(레이아웃·테마·핀)은 WebView 저장소에 있어, 앱이 살아 있는 동안
      // 파일 격리만으로는 지워지지 않는다(Windows 는 rename 자체가 실패해 항상 남는다).
      // 종료 직전 여기서 직접 비우면 "이연" 여부와 무관하게 다음 실행이 초기 화면이 된다.
      try {
        localStorage.clear();
      } catch {
        /* 저장소 접근 실패는 종료를 막지 않는다 */
      }
      await invoke("factory_reset_quit_app", {}).catch(() => {});
    }
  } finally {
    factoryResetting = false;
  }
}

// ★재설치 첫 기동 심문 — 생초보의 "앱 지우고 다시 깔기" 의식과 실제 동작의 어긋남을 닫는다.
// 데이터가 앱 번들 밖(~/.cys·~/.local/state)에 있어, 종전에는 지웠다 다시 깔아도 부서·대화기억·훅이
// 전부 그대로 복원됐다("지웠는데 왜 똑같지?" → 더 위험한 수동 삭제 시도로 이어진다).
//
// ★리뷰 BLOCKER 시정(reviewer-codex·reviewer-gemini 독립 중복 지적): 기본 포커스는 **안전한 쪽**
// (이어서 사용하기)에 둔다. 파괴적 선택지에 포커스를 두면 엔터 1타로 데이터가 격리된다 — 모달이
// 떴다는 사실조차 못 읽은 사용자가 가장 먼저 하는 동작이 엔터다.
// ★ESC·바깥 클릭은 **허용**한다(닫으면 미기록 → 다음 기동에 다시 묻는다). 종전 차단은 모달 트랩을
// 만들고 `choice === null` 경로를 데드 코드로 만들었다(reviewer-gemini MAJOR).
function freshStartModal(
  deptCount: number,
  totalBytes: number,
  liveNotice: string,
): Promise<"fresh" | "keep" | null> {
  return new Promise((resolve) => {
    const gb = totalBytes > 0 ? `${(totalBytes / 1024 / 1024 / 1024).toFixed(1)}GB` : "";
    const ov = document.createElement("div");
    ov.className = "modal-overlay";
    ov.innerHTML =
      `<div class="modal"><h3></h3>` +
      `<p class="modal-label" style="white-space:pre-wrap;max-height:46vh;overflow-y:auto"></p>` +
      `<div class="modal-btns">` +
      `<button class="modal-no">깨끗하게 새로 시작</button>` +
      `<button class="modal-yes">이어서 사용하기</button></div></div>`;
    (ov.querySelector("h3") as HTMLElement).textContent = "이전에 쓰시던 데이터가 남아 있습니다";
    const scale = [deptCount > 0 ? `부서 ${deptCount}개` : "", gb && `대화 기록 ${gb}`]
      .filter(Boolean)
      .join(" · ");
    (ov.querySelector(".modal-label") as HTMLElement).textContent =
      `앱을 새로 설치하셨지만, 예전에 쓰시던 내용이 컴퓨터에 그대로 남아 있습니다.\n` +
      (scale ? `\n남아 있는 것: ${scale}\n` : "") +
      // ★W-1-b: 지금 끊기는 것(실행 중 세션)은 고르기 **전에** 보여 준다 — 종전 확인 모달이 하던 고지.
      (liveNotice ? `\n${liveNotice}\n` : "") +
      `\n● 이어서 사용하기\n` +
      `   예전 부서와 대화 기록을 그대로 불러와 쓰던 대로 이어갑니다.\n` +
      `\n● 깨끗하게 새로 시작\n` +
      `   예전 내용을 보관 폴더로 옮기고 처음부터 시작합니다.\n` +
      `   · 지우는 것이 아니라 옮기는 것이라, 끝난 뒤 보관 폴더 위치를 알려 드립니다.\n` +
      `   · 앱을 계속 쓰시면 약 2주 뒤 자동으로 정리됩니다.\n` +
      `   · 라이선스와 직접 넣으신 파일은 그대로 둡니다.\n` +
      // ★W-2 결정 A: 고르는 순간 실행되지 않는다 — 부팅이 끝난 뒤 기존 초기화 확인 창을 거친다.
      `   · 앱 시작이 모두 끝난 뒤 초기화 확인 창이 열리고, 거기서 안내 문구를 입력하셔야 실제로 진행됩니다.\n` +
      `\n지금 고르기 어려우시면 이 창을 닫으셔도 됩니다 — 다음에 다시 여쭙습니다.`;
    const done = (v: "fresh" | "keep" | null) => {
      ov.remove();
      document.removeEventListener("keydown", onKey);
      resolve(v);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") done(null);
    };
    ov.querySelector(".modal-yes")!.addEventListener("click", () => done("keep"));
    ov.querySelector(".modal-no")!.addEventListener("click", () => done("fresh"));
    ov.addEventListener("click", (e) => {
      if (e.target === ov) done(null);
    });
    document.addEventListener("keydown", onKey);
    document.body.appendChild(ov);
    // 배치는 macOS 관례이자 이 앱의 기존 관례(.modal-no 좌 · .modal-yes 우)를 따른다 —
    // 우측이 기본 동작 자리다. 여기서는 **안전한 쪽**을 그 자리에 놓아 관례와 안전이 일치한다.
    // 포커스도 안전한 쪽에. 엔터 오타의 결과가 "그대로 쓰기"여야 한다.
    setTimeout(() => (ov.querySelector(".modal-yes") as HTMLElement).focus(), 50);
  });
}

// ★W-2 결정 A: 이 흐름은 **묻고 기록만** 한다 — 초기화를 실행하지 않는다. [깨끗하게 새로 시작]을 고르면
// 선택만 돌려주고, start() 가 deferredFreshReset 으로 부팅이 끝난 뒤 기존 툴바 초기화 경로에 넘긴다.
async function freshStartFlow(): Promise<"fresh" | "keep" | null> {
  let ask = false;
  try {
    ask = ((await invoke("fresh_start_check")) as { ask?: boolean }).ask === true;
  } catch {
    return null; // 판정 실패는 무음 — 시작을 막지 않는다(fail-closed: 묻지 않음)
  }
  if (!ask) return null;
  // 규모 고지용 프리뷰(쓰기 0). 실패해도 모달은 띄운다 — 수치 없이라도 선택지를 줘야 한다.
  // (실패하면 세션 수를 '모름'으로 고지한다 — 0 으로 둔갑시키지 않는다.)
  let info: {
    dept_count?: number;
    total_bytes?: number;
    live_sessions?: number;
    live_sessions_known?: boolean;
  } = {};
  try {
    info = (await invoke("factory_reset_preview", {})) as typeof info;
  } catch {
    /* 수치 없이 진행 */
  }
  const liveNotice = freshStartLiveNotice({
    liveSessions: info.live_sessions,
    liveSessionsKnown: info.live_sessions_known === true,
  });
  const choice = await freshStartModal(info.dept_count ?? 0, Number(info.total_bytes ?? 0), liveNotice);
  if (choice === null) return null;
  // 기록은 고른 **즉시** — 초기화 확인 창에서 취소하거나 초기화가 실패해도 같은 질문이 매 기동 반복되지
  // 않게 한다(툴바의 [완전 초기화]는 언제든 쓸 수 있다). ★W-2 결정 C: 기록 실패를 삼키지 않는다 —
  // 기록하지 못했으면 다음 기동에 같은 질문이 다시 나올 수 있음을 보이게 알린다.
  try {
    await invoke("fresh_start_ack");
  } catch (e) {
    stickyToast(
      "fresh-ack-fail",
      "watchdog",
      "선택을 기록하지 못했습니다",
      `${e} — 다음 실행 때 같은 질문이 다시 나올 수 있습니다.`,
    );
  }
  return choice;
}

// 백엔드 부팅 관문(src-tauri reset_gate_status — fail-open 상한까지 반영한 판정) · 조회 실패·형식 이상은 null(모름).
async function bootGateClosed(): Promise<boolean | null> {
  try {
    const v = ((await invoke("reset_gate_status")) as { boot_gate_closed?: unknown }).boot_gate_closed;
    return typeof v === "boolean" ? v : null;
  } catch {
    return null;
  }
}

// 툴바 경로와 부팅 뒤로 미룬 [새로 시작] 경로가 같은 관문 입력을 쓴다(resetconfirm.ts resetGateVerdict).
async function resetGateInput(): Promise<ResetGateInput> {
  const bootGate = await bootGateClosed();
  return {
    uiRestoringMs: startRestoringSince === null ? null : Date.now() - startRestoringSince,
    bootGateClosed: bootGate,
    busy: rotatingDaemon || purgingDept,
    resetting: factoryResetting,
    resetDone: resetCompleted,
  };
}

// ★W-2 결정 A(2026-09-11): [깨끗하게 새로 시작]은 부팅이 끝난 뒤 기존 툴바 초기화 경로(factoryResetFlow —
// 프리뷰·세션 수 고지·문구 타이핑 확인 그대로)로 넘긴다. 부팅 중에는 초기화를 실행하지 않는다 — 온보딩
// (init-pack→.gui-onboarded)·업데이트 팩 반영·조직 복원·레이아웃 복원과 겹치면 훅 없는 영구 반쪽 상태·
// 되살아난 부서·빈 화면이 남는다(reviewer-codex R-1 BLOCKER 2·MAJOR 3). 판정은 resetGateVerdict 한 규칙.
// 기다림 상한 15분 = 부팅 관문 fail-open 상한(10분 · CEO 조건 가)보다 길게 — 부팅 쪽 관문은 대개 이 안에 열리므로
// 상한에 닿는 것은 데몬 교대·부서 삭제 같은 작업이 오래 이어진 경우다(그때는 툴바로 안내하고 끝낸다 — 무한
// 대기·무음 소실 금지).
const FRESH_RESET_WAIT_MS = 15 * 60_000;
async function deferredFreshReset() {
  stickyToast(
    "fresh-wait",
    "feed",
    "⟲ 새로 시작 준비 중",
    "앱 시작 작업(레이아웃 복원·조직 복원 등)이 끝나면 초기화 확인 창이 열립니다 — 확인 창에서 안내 문구를 입력해야 실제로 진행됩니다.",
  );
  const deadline = Date.now() + FRESH_RESET_WAIT_MS;
  while (Date.now() < deadline) {
    const v = resetGateVerdict(await resetGateInput());
    if (v === "drop") {
      dismissToast("fresh-wait");
      return;
    }
    if (v === "go") {
      dismissToast("fresh-wait");
      await factoryResetFlow();
      return;
    }
    await new Promise((r) => setTimeout(r, 1000));
  }
  dismissToast("fresh-wait");
  // ★CEO 조건 (나): 고장이 아니다 — 다른 작업이 끝나기를 기다리다 멈췄을 뿐이고 아무것도 바꾸지 않았다.
  stickyToast(
    "fresh-timeout",
    "feed",
    "⏳ 새로 시작 확인 창을 아직 열지 않았습니다",
    "시작 작업이나 데몬 교대·부서 삭제가 오래 이어져 기다림을 멈췄습니다(아무것도 바뀌지 않았습니다) — 끝난 뒤 툴바의 [완전 초기화]를 눌러 주세요.",
  );
}

// ★W-2-d(reviewer-codex R-1 MAJOR 3): 완전 초기화가 진행 중이거나 끝났으면 start() 의 나머지(레이아웃 복원·
// newSurface)를 하지 않는다 — 초기화로 죽은 데몬에 newSurface 를 보내 빈 화면이 되는 경로 차단. true=멈춤.
function startHaltedByReset(info: HTMLElement): boolean {
  if (!(factoryResetting || resetCompleted)) return false;
  info.textContent = daemonActionBlockedMsg();
  return true;
}

// ---------- toasts (daemon push events) ----------

// ★T-0147-3(2026-07-30): 모든 토스트는 종류 불문 유한 수명을 갖는다(정책=toastttl.ts).
// 소멸해도 내용은 알람 이력(alarmHistory → Control Center '알람' 탭)에 남으므로
// 옛 '무한 수명 토스트'의 근거였던 실사고("사라진 토스트 때문에 실패를 인지 못함")는 이력 + 수동 × + 만료 배너로 대체 방어한다.
let alarmHistory: AlarmRecord[] = [];
const RESTORE_REPLAY_HISTORY_CAP = 9; // Eight details and one overflow summary.
let restoreReplayHistory: AlarmRecord[] = [];

function recordRestoreReplayAlarm(category: string, name: string, detail: string) {
  restoreReplayHistory = pushAlarm(restoreReplayHistory, { ts: Date.now(), category, name, detail }, RESTORE_REPLAY_HISTORY_CAP);
  if (ccOpen && ccTab === "alarms") renderAlarmHistory();
}

function recordAlarm(category: string, name: string, detail: string, id?: string) {
  alarmHistory = pushAlarm(alarmHistory, { ts: Date.now(), category, name, detail, id });
  if (ccOpen && ccTab === "alarms") renderAlarmHistory();
}

// 우상단 × — 자동 소멸을 기다리지 않고 즉시 치울 수 있는 수동 경로(sticky는 id로 정리).
function addToastCloseButton(el: HTMLElement, id?: string) {
  const x = document.createElement("button");
  x.className = "toast-x";
  x.type = "button";
  x.title = "닫기";
  x.textContent = "×";
  x.addEventListener("click", (e) => {
    e.stopPropagation();
    if (id) {
      noteToastClosedByUser(id); // ★R1F-UB(S4 m3): '사용자가 닫음' 표식은 이 × 경로에서만 선다(수명 만료·갱신·탭 정리는 dismissToast 만 부른다) — 팀원 부팅 안내가 쓴다
      dismissToast(id);
    } else el.remove();
  });
  el.appendChild(x);
}

/// `onClick` — 토스트 본문을 눌렀을 때의 동작(선택). 완전 초기화 완료 후 격리 폴더를 여는
/// 것처럼 **행동으로 이어지는 안내**에만 쓴다(P1-2). 닫기 버튼 클릭과는 분리한다.
function toast(category: string, name: string, detail: string, onClick?: () => void, restoreReplay = false) {
  if (restoreReplay) recordRestoreReplayAlarm(category, name, detail);
  else recordAlarm(category, name, detail);
  const box = document.getElementById("toasts")!;
  const el = document.createElement("div");
  el.className = toastClassName(category); // 등급색 서식의 단일 진실(sticky 와 같은 함수)
  el.innerHTML = `<span class="toast-name"></span><span class="toast-detail"></span>`;
  (el.querySelector(".toast-name") as HTMLElement).textContent = name;
  (el.querySelector(".toast-detail") as HTMLElement).textContent = detail;
  if (onClick) {
    el.style.cursor = "pointer";
    el.addEventListener("click", (e) => {
      if ((e.target as HTMLElement).closest(".toast-x")) return; // 닫기(×)는 제외
      onClick();
    });
  }
  addToastCloseButton(el);
  box.appendChild(el);
  setTimeout(() => el.remove(), toastTtl("volatile").ttlMs);
}

// 지속형(sticky) 토스트 — id로 갱신/제거하고, 갱신마다 TTL 타이머가 리셋된다(debounce).
// 완료·실패 때 dismissToast로 내리는 기존 계약은 그대로 유지되고, 페어가 유실돼도
// TTL이 최후 방어선으로 화면을 정리한다(구 구현은 타이머가 없어 영구 잔존했다).
const stickyToasts = new Map<string, { el: HTMLElement; timer: ReturnType<typeof setTimeout> }>();

/// `onClick`(선택) — 본문을 눌렀을 때의 동작. ★(0.14.41 · U14) **대입**(`el.onclick =`)으로 건다:
/// 같은 id 는 요소를 재사용하므로 addEventListener 로 붙이면 다시 띄울 때마다 처리기가 쌓여
/// 한 번 클릭에 동작이 n번 나간다(반박 M6). 대입은 매번 **교체**이고, onClick 없이 다시 띄우면 걷힌다.
/// 닫기(×)는 제외한다(toast 와 같은 규칙 — 닫기 버튼은 자체 stopPropagation 도 한다).
function stickyToast(id: string, category: string, name: string, detail: string, onClick?: () => void) {
  recordAlarm(category, name, detail, id);
  const box = document.getElementById("toasts")!;
  const prev = stickyToasts.get(id);
  const plan = toastTimerPlan("sticky", id, !!prev);
  if (prev && plan.clearPrevious) clearTimeout(prev.timer);
  let el = prev?.el;
  if (!el) {
    el = document.createElement("div");
    el.innerHTML = `<span class="toast-name"></span><span class="toast-detail"></span>`;
    addToastCloseButton(el, id);
    box.appendChild(el);
  }
  // (MINOR-N4) 등급색은 **낼 때마다** 다시 못박는다. 예전에는 생성 시점에 한 번만 정해져,
  // 같은 id 로 실패(watchdog) → 성공(system)이 오면 본문만 '✅'로 바뀌고 테두리는 경고색 그대로
  // 남았다 — 등급을 표시하는 유일한 장치가 거짓말을 한다. 자식 노드(본문·닫기 버튼)는 그대로다.
  el.className = toastClassName(category);
  (el.querySelector(".toast-name") as HTMLElement).textContent = name;
  (el.querySelector(".toast-detail") as HTMLElement).textContent = detail;
  el.style.cursor = onClick ? "pointer" : "";
  el.onclick = onClick
    ? (e: MouseEvent) => {
        if ((e.target as HTMLElement | null)?.closest?.(".toast-x")) return; // 닫기(×)는 제외
        onClick();
      }
    : null;
  const timer = setTimeout(() => {
    dismissToast(id);
    // 고위험 실패(purge-fail-* 등)는 조용히 사라지지 않는다 — OS 배너로 1회 보강(D2b 계승).
    if (needsExpiryBanner(id)) {
      const b = expiryBannerText(name, detail);
      osBanner(b.title, b.body);
    }
  }, plan.ttlMs);
  stickyToasts.set(id, { el, timer });
}

/// ★(0.14.41 · U14) 시스템 설정의 해당 화면 열기 — target 은 고정 목록(Rust 쪽 고정 URL 표와 짝).
/// 실패(비-macOS·구 백엔드)는 조용히 무시한다 — 안내 문구는 이미 화면에 있다.
function openPrivacySettings(target: PrivacyTarget): void {
  void invoke("open_privacy_settings", { target }).catch(() => {});
}

function dismissToast(id: string) {
  const t = stickyToasts.get(id);
  if (t) {
    clearTimeout(t.timer); // 타이머 짝 해제 — 없으면 재사용 id에서 유령 만료가 남는다
    t.el.remove();
    stickyToasts.delete(id);
  }
}

// 알람 이력 탭 — 소멸한 토스트를 세션 내에서 다시 볼 수 있는 수용처(최신순).
function renderAlarmHistory() {
  const box = document.getElementById("cc-alarm-list");
  if (!box) return;
  renderAlarmRecords(box, alarmHistory);
  if (restoreReplayHistory.length === 0) return;

  let replayList = document.getElementById("cc-restore-replay-list");
  if (!replayList) {
    const section = document.createElement("div");
    section.className = "cc-section";
    const title = document.createElement("div");
    title.className = "cc-h";
    title.textContent = "다시 표시한 복원 알림";
    replayList = document.createElement("div");
    replayList.id = "cc-restore-replay-list";
    section.append(title, replayList);
    box.parentElement?.before(section);
  }
  renderAlarmRecords(replayList, restoreReplayHistory);
}

function renderAlarmRecords(box: HTMLElement, records: readonly AlarmRecord[]) {
  box.textContent = "";
  if (records.length === 0) {
    const empty = document.createElement("div");
    empty.className = "cc-board-note";
    empty.textContent = "표시된 알람이 없습니다.";
    box.appendChild(empty);
    return;
  }
  for (const a of records) {
    const row = document.createElement("div");
    row.className = `alarm-item ${a.category}`;
    const meta = document.createElement("div");
    meta.className = "al-meta";
    meta.textContent = `${formatAlarmTime(a.ts)} · ${a.category}${a.id ? ` · ${a.id}` : ""}`;
    const title = document.createElement("div");
    title.className = "al-title";
    title.textContent = a.name;
    const body = document.createElement("div");
    body.className = "al-body";
    body.textContent = a.detail;
    row.append(meta, title, body);
    box.appendChild(row);
  }
}

// OS 네이티브 배너(B4): 채팅창 밖에서도 고우선 이벤트 포착. 권한 거부·미지원은 무해(try/catch).
async function osBanner(title: string, body: string) {
  try {
    let granted = await isPermissionGranted();
    if (!granted) granted = (await requestPermission()) === "granted";
    if (granted) sendNotification({ title, body });
  } catch {
    /* 권한 거부·플러그인 미지원 — 무해 */
  }
}

// ---------- ★TOAST 축(오너 2026-10-15 「전부 보이지 않게」): 데몬 이벤트가 밀어 올린 사람 싱크를 끈다 ----------
// 판별자는 **출처**다(부서장 판정): 사용자가 아무것도 하지 않았는데 데몬 이벤트(`onDaemonEvent`)가 띄운 박스·배너·화면 전환만 끈다.
// 사용자 행동의 응답(전송 실패·전출 실패·복사됨)과 업데이트 경로·앱 백엔드 알림(안전모드·번들 손상 등)은 toast/stickyToast/osBanner 를 **직접** 불러 그대로 남는다.
// ⛔toast()/stickyToast()/osBanner() 첫 줄에 통짜 가드를 두지 않는다(출처를 구별할 수 없다). ⛔onDaemonEvent 에서 early return 하지 않는다(AT-10 — 비표시 부작용이 함께 죽는다).
// 출처 = 호출 경로: onDaemonEvent 본문은 이 세 래퍼를 부르고, 직접 호출은 **넷뿐**이다(시험 toastaxis 가 소스에서 센다) —
//   approval.stalled 블록의 toast/osBanner/openFeed 셋(부서장 판정 R5 — 보류 = 복원) + feed.item.created 분기의 osBanner 하나(R2 — `--wait` 대기 항목 중 auto_route 아닌 것의 생성 시점 알림. R6 의 approval.request 직접 배너는 범주 오류라 되돌렸다).
function daemonToast(...a: Parameters<typeof toast>): void {
  if (alertsQuiet("toast")) return;
  toast(...a);
}
function daemonStickyToast(...a: Parameters<typeof stickyToast>): void {
  if (alertsQuiet("stickyToast")) return;
  stickyToast(...a);
}
function daemonOsBanner(title: string, body: string): void {
  if (alertsQuiet("osBanner")) return;
  void osBanner(title, body);
}
function onDaemonEvent(event: Record<string, unknown>) {
  const name = String(event.name ?? "");
  const category = String(event.category ?? "");
  const payload = (event.payload ?? {}) as Record<string, unknown>;
  const sid = event.surface_id;

  // --- name-우선 전용 처리(B1) : name 매칭이 category 폴백보다 우선 ---
  if (name === "approval.request") {
    daemonToast("approval", "⚠ 승인 대기", `${payload.role ?? ""} ${payload.surface_ref ?? ""} — ${String(payload.excerpt ?? "").slice(0, 100)}`);
    // ★TOAST R2: 이 이벤트는 pane 화면 패턴이 올린 승인(governance.rs 의 감지)이라 R6 의 배너 복원은 **범주 오류**였고 되돌린다(래퍼 경유 = 꺼짐) — 이 승인에는 stalled 3표면(R5 복원)이라는 상승 경로가 있다.
    //   `--wait` 요청자의 대기 항목은 이 이벤트가 아니라 feed.item.created 로 온다 — 그 면은 아래 feed.item.created 분기의 배너 1면이다(근거·수치는 toastaxis.test.ts AT-19 가 소스에서 읽는다).
    daemonOsBanner("⚠ 승인 대기", `${payload.role ?? ""} ${payload.surface_ref ?? ""} — ${String(payload.excerpt ?? "").slice(0, 100)}`); // B4 OS 배너(고우선)
    // 자동 화면전환 없음 — 페인 승인 프롬프트는 master 즉각 자동승인 관할.
    // 토스트·OS 배너·사이드바 배지로만 알린다(feed.item.created의 유예 경로와 정합).
    refreshFeed();
    refreshSidebarStatus(); // 사이드바 ⚠ 배지 갱신 (B3)
    return;
  }
  if (name === "approval.stalled") {
    // master가 stall 임계(기본 5분) 내 처리하지 못한 승인 = 사람 개입 필요 신호 —
    // 이때만 화면을 전환한다(승인 UX 원칙: 알림과 포커스 강탈의 분리, escalation 짝).
    toast("approval", "⚠ 승인 방치", `${payload.surface_ref ?? ""} ${String(payload.title ?? "").slice(0, 80)} — ${payload.age_secs}s 경과`);
    osBanner("⚠ 승인 방치 — 사람 확인 필요", `${payload.surface_ref ?? ""} ${String(payload.title ?? "").slice(0, 80)}`);
    openFeed();
    refreshFeed();
    refreshSidebarStatus();
    return;
  }
  if (name === "context.threshold") {
    daemonToast("threshold", `🔋 컨텍스트 ${payload.context_pct}%`, `${payload.role ?? ""} ${payload.surface_ref ?? ""} ≥ ${payload.threshold}% — ${payload.action ?? ""}`);
    // ★WP6-2 — 결측을 0 으로 접지 않는다. 이 페이로드는 데몬 에지 게이트(handlers.rs maybe_fire_context_threshold)가
    //   임계 교차를 이미 판정한 **단일값**(+source)이라 usage/status 축이 없어 pickCtx 대상이 아니다.
    //   숫자가 아니면 배너를 안 띄운다(판정 불가 = 무발화 · "0%" 위장 없음). 80 임계는 불변.
    const evPct = payload.context_pct;
    if (typeof evPct === "number" && evPct >= 80)
      daemonOsBanner(`🔋 컨텍스트 ${evPct}%`, `${payload.role ?? ""} ${payload.surface_ref ?? ""} ≥ ${payload.threshold}% — ${payload.action ?? ""}`); // B4 OS 배너(≥80만)
    refreshSidebarStatus();
    return;
  }
  if (name === "pane.idle") {
    daemonToast("idle", "💤 노드 유휴", `surface:${sid} — ${payload.idle_seconds}s 무출력`);
    refreshSidebarStatus();
    return;
  }
  if (name === "master.idle") {
    // ★G2 결함 8(W3-B): v2 데몬의 정보성 침묵 신호 — idle 은 alert 가 아니다.
    //   ① OS 배너 없음·화면 전환 없음(id 접두 "master-idle:"은 BANNER_ON_EXPIRY_PREFIXES
    //      비매칭 = 만료 시에도 배너 0 — toastttl.ts).
    //   ② 무한 토스트 금지: stickyToast(role별 안정 id)로 dedupe — 데몬측 디바운스
    //      (기본 300s)와 무관하게 화면에는 role당 1장만 갱신되고 TTL 로 유한 소멸한다.
    //      (BLOCKER 실측: category 폴백 레인의 무dedupe 토스트가 5분마다 영구 적층 —
    //       category="info"는 아래 폴백 3종(health/watchdog/feed) 어디에도 없어 낙하하지
    //       않지만, name-first 핸들러가 없으면 운영자 가시성이 0이 된다. 이 핸들러가
    //       '조용한 배지+알람 기록' 층위로 가시성을 보존한다 — 설계 rationale.)
    //   ③ 알람 이력: stickyToast→recordAlarm(id) — 같은 id는 최신 1건으로 합쳐져
    //      이력 링버퍼를 잠식하지 않는다(pushAlarm coalesce).
    const role = String(payload.role ?? "master");
    daemonStickyToast(
      `master-idle:${event.socket_slug ?? ""}:${role}`,
      "idle",
      "💤 master 유휴",
      `surface:${sid} ${role} — ${payload.idle_secs}s 무출력(임계 ${payload.threshold_secs}s)`,
    );
    refreshSidebarStatus();
    return;
  }
  if (name === "agent.exited") {
    daemonToast("alert", "❌ 에이전트 사망", `surface:${sid} ${payload.role ?? ""}`);
    daemonOsBanner("❌ 에이전트 사망", `surface:${sid} ${payload.role ?? ""}`); // B4 OS 배너(고우선)
    refreshSidebarStatus();
    // ★정합기 리셋 훅(스펙 D4 ②): 앱 즉사(SIGKILL — 복원 시퀀스 없음)로 유출·잔존한 트래킹을
    // 소등한다. 조준은 socket_slug **실해석 성공** pane 만(:5194 선례 — slug 부재·미해석 시
    // 기본 데몬 폴백 금지, 생략: 타 부서 동일 sid pane 의 정합기 오파괴 방지).
    // 에포크 가드: 이벤트 채널(cys-event)과 출력 스트림은 순서 보장이 없다 — 수신 시점 세대를
    // 캡처하고 한 태스크 양보 뒤 비교해, 그 사이(딜리버리 스큐 창) 새 앱의 명시 DECSET/alt
    // 전이가 관측됐으면 장부 소거를 생략(새 앱 상태 보호)하고 상수 소등 주입만 멱등 수행한다.
    // 관측 카운터는 필터의 세대 번호(trackfilter.generation)로 구현돼 있다.
    const exSock = event.socket_slug ? socketForSlug.get(String(event.socket_slug)) : undefined;
    if (exSock && sid != null) {
      const rt = panes.get(paneKey(Number(sid), exSock));
      if (rt) {
        const gen = rt.trackFilter.generation();
        window.setTimeout(() => {
          const live = panes.get(paneKey(Number(sid), exSock));
          if (live !== rt) return; // pane 이 이미 파괴·교체됨 — dispose 된 term 에 write 금지
          rt.trackFilter.clearLedgerIfGeneration(gen); // 세대 변화 시 장부 보존(소거 생략)
          rt.term.write(MOUSE_ALL_OFF); // 상수 소등 주입은 항상 멱등(1049l 미포함·필터 우회)
        }, 0);
      }
    }
    return;
  }
  if (name === "master.deadman") {
    // v2(G2)는 role·axis 등 additive 필드를 싣고, v1 은 {reason,idle_secs}뿐 — payload.role
    // 폴백이 양 버전을 모두 흡수한다(governance.rs). reason 은 verbatim 표시라 신규값
    // ("shell process dead"/"agent process dead" 등)도 자연 수용 — 핸들러 무변경(W3-B).
    daemonToast("alert", "🚨 master 무응답(deadman)", `surface:${sid} ${payload.role ?? ""} ${payload.reason ?? ""}`);
    daemonOsBanner("🚨 master 무응답(deadman)", `surface:${sid} ${payload.reason ?? ""}`); // B4 OS 배너(고우선)
    return;
  }
  if (name === "queue.starved") {
    // S5: 오너 지시 "내 눈에 보이는 모든 곳에서 나타나지 않게 하라" · "내부 신호는 없애지말라"
    // queue.starved 이벤트는 계속 수신하고 early return을 유지하여 category 폴백 사슬로 새지 않게 하되,
    // 화면 렌더링(stickyToast, osBanner, recordAlarm)과 억제 상태를 완전히 제거한다.
    return;
  }
  if (name === "queue.delivered") {
    // ★0.14.43(UI2) / S5: 막힘 토스트는 제거되었으나 조기 return 계약은 유지한다.
    return;
  }
  if (name === "status.changed" || name === "task.changed") {
    if (name === "status.changed") refreshSidebarStatus(false, true); // toast 없음(빈도 높음) — 사이드바만
    // Tasks Control Center 실시간 갱신: 부서(socket_slug)×노드(surface_id) 셀 패치. 폴링 없이 즉시.
    const slug = event.socket_slug ? String(event.socket_slug) : "";
    if (slug && sid != null) upsertTaskCell(slug, Number(sid), payload);
    return;
  }
  if (name === "osc.notify") {
    daemonToast("osc", `🔔 ${payload.title ?? "알림"}`, `surface:${sid} — ${String(payload.body ?? "").slice(0, 120)}`);
    return;
  }

  if (category === "health") {
    daemonToast("health", `⚠ ${name}`, `surface:${sid} rule=${payload.rule} — ${String(payload.line ?? "").slice(0, 120)}`);
  } else if (category === "watchdog") {
    const detail =
      name === "watchdog.duplicate_procs"
        ? `중복 서버 ${payload.count}개: ${String(payload.cmdline ?? "").slice(0, 80)}`
        : JSON.stringify(payload).slice(0, 120);
    daemonToast("watchdog", `🐕 ${name}`, detail);
  } else if (category === "repair") {
    // 「스스로 해결」(T5b · C5 5.8): 수리 최종 승인 카드는 알리기만 한다 — 확인 창·패널을 저절로 열지 않는다(팀 만들기 제안과 같은 규칙).
    if (name === "repair.approval.created") daemonToast("feed", REPAIR_TOAST_TITLE, REPAIR_TOAST_BODY);
    if (name === "repair.approval.created" || name === "repair.approval.resolved") {
      refreshFeed();
      refreshSidebarStatus();
    }
  } else if (category === "feed") {
    if (name === "feed.item.created") {
      // ★U16: 팀 만들기 제안은 확인 창을 자동으로 띄우지 않는다(포커스 탈취·취소 사고 · 반박 M6) — 안내만.
      // ★U10(0.14.41): 그 밖의 kind는 정보성(각성 훅·부트 실패·편성·CEO 알림 등)이면 'ℹ 알림', 아니면 '📥 승인 요청'.
      if (payload.kind === TEAM_CREATE_KIND)
        daemonToast("feed", "팀 만들기 제안 1건", `${String(payload.title ?? "")} — Control Center 의 '승인 Feed' 탭 카드에서 [확인 창 열기]를 누르세요.`);
      else daemonToast("feed", feedCreatedToastTitle(payload.kind), String(payload.title ?? ""));
      // ★TOAST R2(codex MAJOR-1): `cys feed push --wait` 요청자가 기다리는 항목 중 **기계 라우트가 없는**(auto_route 아님) 것에만 OS 배너 **한 면**을 직접 남긴다 — 토스트·Feed 자동 전환·배지는 꺼진 채, auto_route 항목은 기계 라우트(W3.4)가 있어 무음.
      //   사유는 크기가 아니라 **시점**: 이 항목은 stalled 의 대상이 아니라서(그 스캔은 kind==approval ∧ 데몬 발행 id 만 센다) 생성 시점 알림이 유일한 경로다. 근거 소스는 toastaxis.test.ts AT-19 가 읽고, 발행 모양은 AT-20 이 producer 소스에서 읽는다.
      if (payload.wait === true && payload.auto_route !== true) osBanner(feedCreatedToastTitle(payload.kind), String(payload.title ?? "")); // 직접 호출 — 출처 예외(래퍼 아님)
      // ★R1F-UB(S4 B1): 편성 결과(formation-*) feed 는 팀원 부팅 안내를 건드리지 않는다 — 편성 도구(javis_formation.py _feed)는 소켓 지정 없이 `cys feed push` 를 불러 **본부 데몬**으로 가고,
      //   화면의 socketForSlug 에는 부서 소켓만 있어 그 이벤트의 socket_slug 를 새로 만든 부서 탭에 대응시킬 수 없다(종전 배선은 닿지 않았다). 팀원 안내의 완료 판정은
      //   3초 틱이 받는 그 팀 소켓의 좌석 목록(checkDeptFormationNotices)이다. 위의 일반 알림(ℹ 알림 · 부서 팀 편성 완결)은 종전 그대로다.
      // 즉시 전환하지 않는다 — master/CEO 자동 승인 유예 후에도 pending인 항목만
      // 사람 개입 필요로 보고 전환한다(자동 승인분은 무전환).
      // W3.4: auto_route 항목은 90초 기본 + CEO 활성 동적 연장, 비대상 wait 항목은 30초.
      const autoRoute = payload.auto_route === true;
      if ((payload.wait === true || autoRoute) && !alertsQuiet("feedSwitch")) // ★TOAST: 유예 후 자동 Feed 화면 전환 예약은 데몬 이벤트 출처 — 끈다(스케줄러 배선·위임 한 줄은 그대로)
        scheduleFeedSwitchIfStillPending(String(payload.request_id ?? ""), autoRoute);
    }
    refreshFeed();
    refreshSidebarStatus(); // 피드 이벤트 시 집계 배지 갱신(멀티부서 정합)
  } else if (name === "surface.exited" || name === "surface.closed" || name === "surface.reaped") {
    // 종료 즉시 죽은 pane 자동 제거 (A안) — 데몬 reap을 기다리지 않는다. 멱등.
    // 멀티마스터 F4: 출처 데몬을 socket_slug로 특정해 그 부서 pane만 제거(타 부서 같은 sid 보호).
    const sock = event.socket_slug ? socketForSlug.get(String(event.socket_slug)) : undefined;
    if (event.socket_slug && !sock) return; // slug 명시됐는데 미해결 → 기본 데몬 폴백 금지(타부서 동일 sid 오제거 방지)
    removeDeadPane(Number(sid), sock, name !== "surface.closed" && !isClosingSid(Number(sid), sock));
  }
}

// ---------- startup / session restore ----------

// Catch-up uses the same callback and attempt IDs as live restore events.
function replayPendingRestoreOutcomes(): void {
  void invoke("replay_pending_restore_outcomes").catch(() => {});
}

async function start() {
  const info = document.getElementById("daemon-info")!;
  // ★T2 안전모드 pull(emit-before-listen 레이스 회피): 백엔드가 비정규 실행 위치(translocation/DMG 등)
  // 면 데몬이 뜨지 않아 아래 daemon-ready await 가 영원히 안 풀린다. 그 await **전에** 백엔드를 직접
  // 조회해(데몬 무관 순수 커맨드) 안내를 확정 표시한다. translocation-blocked 이벤트는 벨트앤서스펜더
  // 로 유지되며, 같은 토스트 id("safe-mode")라 중복 발화해도 dedupe 된다.
  try {
    const guidance = await invoke("boot_verdict");
    if (typeof guidance === "string" && guidance) {
      stickyToast("safe-mode", "health", "안전모드 — 설치 위치를 옮겨 주세요", guidance);
    }
  } catch {
    /* 비-macOS·조회 실패는 정상 부트로 흘려보냄(안전모드는 macOS 전용 게이트) */
  }
  // ★설치본 무결성 pull(ATOMIC-1 짝 · 2026-08-01 "손상되었기 때문에 열 수 없습니다" 실사고):
  // 정규 위치에 설치됐는데도 구성요소가 빠진 '반쪽 번들'이면 어떤 파일이 없는지와 재설치 절차를
  // 알린다. 안전모드와 **별개 토스트**다 — 원인도 처방도 다르므로 같은 제목에 섞으면 오히려
  // 사용자를 헤매게 한다("위치를 옮기라"고 해도 해결되지 않는 고장이다). bundle-damaged 이벤트는
  // 벨트앤서스펜더(같은 id 라 중복 발화해도 dedupe).
  //
  // ★봉인 파손 합산(F3 격차1 · SEAL-DIAG): 이 pull 은 구조 결손만이 아니라 **캐시된 코드서명
  // 봉인 파손 판정**도 백엔드가 합산해 돌려준다(src-tauri bundle_integrity → merge_integrity_pull).
  // 봉인 자가진단의 push(bundle-damaged emit)는 아래 listen 등록 **전**에 나가면 유실되는데
  // (emit-before-listen 레이스 — 리로드·기동 타이밍), 이 pull 이 그 유실을 기계적으로 회수한다.
  // ★중복 토스트 금지: push 가 먼저(또는 나중에) 와도 토스트 id 가 "bundle-damaged" 하나라
  // stickyToast 가 같은 엘리먼트를 재사용한다(같은 id 재호출 = 갱신·TTL 리셋 — 화면엔 한 줄).
  // 둘 다 결론이 "재설치"라 어느 쪽 문구가 남아도 안내는 어긋나지 않는다.
  try {
    const damage = await invoke("bundle_integrity");
    if (typeof damage === "string" && damage) {
      stickyToast("bundle-damaged", "health", "설치본이 온전하지 않습니다 — 재설치 필요", damage);
    }
  } catch {
    /* 비-macOS·번들 밖 실행은 해당 없음 */
  }
  // ★업데이트 미설치 알림 pull(0.14.43 · J2): 설치본 무결성 pull **바로 뒤**. 데몬과 무관한 파일 판정이라 daemon-ready 대기 앞에 둔다.
  //   fire-and-forget — 이후 부트 코드는 이 결과에 무의존이고, 윈도우에서는 스마트 앱 컨트롤 조회(reg 1회)가 붙을 수 있어 직렬 await 로
  //   기동을 늦추지 않는다. 판정·재시도·실패 무시는 pullUpdateAttemptReport 가 한다(알림 id = UPDATE_FAILED_TOAST_ID).
  void pullUpdateAttemptReport();
  // ★INST-1 온보딩 카드(P4-4 · claude CLI 미설치): 의무 CLI가 없으면 팀 부트가 통째로 서는데
  // 종전 신호(boot-warning 계열)는 실패 사실만 말하고 설치 방법이 없었다. 판정·문구는 백엔드
  // claude_missing_hint가 cys agent-detect 단일 오라클(CS-1③)의 typed installed:false + hint
  // (= install_hint SOT · 플랫폼 분기 완비)를 그대로 전달한다 — 여기서 판정 재구현·문자열 스니핑·
  // 문구 사본 금지. 데몬 무의존 판정이라 daemon-ready 대기 **앞**에 둔다(claude 부재 기계에서
  // 부트가 안 풀려도 이 카드는 뜬다).
  // 수명 계약(T-0147-3 + P4-4): 이벤트 소멸 신호에 걸지 않는다(발행자 부재 시 불소멸 실사고 —
  // formation-complete 전례). 기본 소멸은 sticky TTL 자연 소멸 + 매 기동 이 pull 재판정(설치되면
  // 자연히 안 뜸)이고, 카드가 화면에 남아 있는 동안만 저빈도 재판정을 돌려 설치 감지 시 즉시
  // 내린다. 재판정 루프는 카드 소멸(TTL·수동 닫기)과 함께 스스로 멈춘다 — 상주 폴링 금지,
  // 닫힌 카드를 되살리는 재점등 스팸 금지(재점등은 다음 기동의 재판정 몫).
  // ★SF-1(P4 수정 라운드): fire-and-forget — 이후 부트 코드는 이 결과에 무의존인데 직렬 await 는
  // 기동을 agent-detect 의 전 어댑터 스윕(어댑터별 which/where 스폰 · Defender 콜드스타트 기계에서
  // 수백 ms급)만큼 지연시켰다. 비동기 분리로 기동 지연 0 — daemon-ready listen 등록이 그만큼
  // 앞당겨져 emit-before-listen 창은 오히려 좁아진다(놓친 경우도 300ms daemon_status 프로브가 회수).
  void (async () => {
    try {
      const hint = await invoke("claude_missing_hint");
      if (typeof hint === "string" && hint) {
        stickyToast("claude-missing", "health", "Claude Code CLI가 없습니다", hint);
        const recheck = setInterval(() => {
          // ★SF-2 결선 명시: 이 루프의 유일한 상시 종료 조건은 stickyToasts 맵에서 id 가 사라지는
          // 것이고, 삭제 경로는 dismissToast 하나로 수렴한다(TTL 만료 타이머·닫기 버튼
          // addToastCloseButton·아래 설치 감지 — 전부 dismissToast 호출). dismissToast 가 맵
          // delete 를 잃으면 이 루프는 "최대 TTL+틱 내 자연 종료" 상한이 깨져 다음 기동까지
          // 20s 폴링으로 남는다 — stickyToast/dismissToast 의 맵 계약을 바꾸면 이 결선도 함께 보라.
          if (!stickyToasts.has("claude-missing")) {
            clearInterval(recheck); // 카드가 이미 없다(TTL 소멸·수동 닫기) — 루프 종료
            return;
          }
          void (async () => {
            try {
              const again = await invoke("claude_missing_hint");
              if (!(typeof again === "string" && again)) {
                clearInterval(recheck);
                dismissToast("claude-missing"); // 설치 감지(또는 판정 불가로 전환) — 즉시 제거
              }
            } catch {
              /* 일시 판정 실패는 다음 틱 — 미판정을 미설치로 오보하지 않는다 */
            }
          })();
        }, 20_000);
      }
    } catch {
      /* 오라클 실행 실패·판정 불가는 무음(백엔드 계약 ③과 동일 방향) */
    }
  })();
  await new Promise<void>((resolve) => {
    listen("daemon-ready", () => resolve());
    listen("daemon-error", (e) => {
      info.textContent = `daemon error: ${e.payload}`;
    });
    // ★신선 머신 부트 수리 짝(오너 2026-07-15): 백엔드 재시도 4회째 발화 — 상단바 텍스트는
    // 초보자가 놓치므로 sticky 토스트로 로그인 항목 승인 안내(데몬이 뜨면 daemon-ready가 진행).
    // ★(0.14.41 · U14) 목록에 실제로 보이는 두 줄(「cys」·개발자 이름)을 말하고, 누르면 그 화면을 연다(맥).
    listen("daemon-retry-hint", () => {
      stickyToast(
        "daemon-hint",
        "health",
        "데몬 시작 대기 중",
        loginItemsGuide(IS_MACOS),
        IS_MACOS ? () => openPrivacySettings("login") : undefined,
      );
    });
    listen("daemon-ready", () => dismissToast("daemon-hint"));
    // ★프로브 회수·재진입 가드(2026-09-16 성찰 2회): 종전 `clearInterval` 은 **프로브 자신이
    // 성공했을 때만** 돌았다. 대기를 먼저 푸는 경로(daemon-ready 리스너)로 빠지면 인터벌이 남고,
    // 데몬이 먹통이면 300ms 마다 기본 소켓에 요청을 계속 얹는다 — Tauri 가 소켓별로 직렬화하므로
    // 그대로 대기열이 된다(앱에서 가장 빠른 무가드 루프였다 · A① 폭주 축).
    // 어느 경로로 풀리든 한 곳(stop)에서 회수하고, 직전 프로브가 안 끝났으면 이번 tick 은 쏘지 않는다.
    let probe: ReturnType<typeof setInterval> | undefined;
    const stop = () => {
      if (probe !== undefined) clearInterval(probe);
      probe = undefined;
      resolve();
    };
    listen("daemon-ready", stop);
    probe = setInterval(() => {
      if (!claimFlight("probe:default")) return; // 직전 프로브가 아직 안 끝났다
      const call = invoke("daemon_status");
      releaseFlightWhenSettled("probe:default", call);
      void call.then(stop, () => {
        /* not yet — 다음 tick */
      });
    }, 300);
  });

  // ★W-2-d: 데몬을 기다리는 동안 완전 초기화가 끝났으면(데몬이 뜨지 않는 기계의 복구 초기화) 복원하지 않는다.
  if (startHaltedByReset(info)) return;
  // ★W-2 결정 A: 여기부터 start() 가 끝날 때까지는 초기화와 겹치지 않는다(resetGateVerdict uiRestoringMs ·
  // start() 가 멈추면 RESET_GATE_FAIL_OPEN_MS 뒤 fail-open).
  startRestoringSince = Date.now();
  // ★기본(본부) 데몬 왕복도 상한을 통과한다(2026-09-16 성찰 2회 · blocker). 종전에는 이 한 줄만
  // 맨몸이었다 — `ensure_daemon` 은 **connect 성공**만으로 Ok 를 주고 백엔드가 곧바로 daemon-ready
  // 를 쏘므로, bind·listen 은 됐지만 handler 가 먹통(accept 후 무응답)인 데몬에서는 위 대기가 풀린
  // 뒤 여기서 **영원히** 멈췄다. 그러면 render() 도 `started = true` 도 못 가 화면 전체가 백지가 되고
  // (A④) 3초 자가치유도 꺼진 채 남는다(A③). hang 이라 start() 의 catch 복구조차 돌지 않는다.
  // 상한을 넘겨도 **복원은 계속한다** — 기본 소켓은 아래 소켓별 조회에서 ok:false 로 떨어져
  // 기존 보존 경로를 타고, 살아 있는 부서 탭들은 정상 복원된다(USER-MANUAL 에 적은 계약 그대로).
  // ★U2(0.14.41): 소켓별 데몬 세대(started_at+pid)·기동 시각 — **이미 부르는** daemon_status 응답에서만 읽는다(새 왕복 0).
  //   세대가 저장본과 다르면 옛 sid 를 믿지 않고 역할로만 결속하고, 데몬이 젊을 때만 빈 역할 칸을 보류한다.
  const identBySock = new Map<string | undefined, DaemonIdent>();
  try {
    const status = (await rpcT(invoke("daemon_status"), T_STATUS)) as Record<string, unknown>;
    identBySock.set(undefined, daemonIdentOf(status));
    info.textContent = `daemon pid=${status.daemon_pid} sock=${status.socket_path}`;
  } catch {
    info.textContent = "데몬 응답 없음 — 화면은 계속 사용할 수 있습니다(연결되면 자동으로 붙습니다)";
  }

  // ★재설치 첫 기동 심문 — 데몬 가동 확정 직후, 워크스페이스 복원 **전**에 묻는다.
  // ★W-2 결정 A: 여기서는 **묻고 기록만** 한다. [깨끗하게 새로 시작]은 부팅(이 복원 구간 + 백엔드의 온보딩·
  // 업데이트 반영·조직 복원)이 끝난 뒤 기존 툴바 초기화 경로로 넘긴다 — 부팅과 겹친 초기화는 훅 없는 영구
  // 반쪽 상태·빈 화면을 남긴다. 기다림은 지금 시작하고(start() 가 도중에 실패해도 10분 상한으로 정직하게
  // 끝난다), 실제 확인 창은 관문이 열린 뒤에만 뜬다.
  const freshChoice = await freshStartFlow();
  // ★W-3-b(reviewer-codex R3-M1): 안내창 체류는 복원 구간 상한(RESET_GATE_FAIL_OPEN_MS)에 넣지 않는다 — 사람이 안내창을
  // 10분 넘게 열어 두면 상한이 복원을 시작하기도 전에 소진돼, 정상 복원 중에 초기화 확인 창이 열렸다. 상한 시계는 복원
  // 작업이 실제로 시작되는 지금부터 다시 잰다(안내창이 떠 있는 동안에는 툴바가 모달에 가려지고 [새로 시작] 대기도 시작
  // 전이라, 그 사이에 열리는 초기화 경로가 없다).
  startRestoringSince = Date.now();
  if (startHaltedByReset(info)) return;
  if (freshChoice === "fresh") void deferredFreshReset();

  // 버전 스큐 세대교체(메인 + 부서 데몬) — 시작 1회 + 5분 주기 재검(B). 무중단 rename-swap의 짝으로
  // 구 데몬(lame-duck) 스큐를 비차단 배지로 알리고, 잃을 세션 0인 노드는 무손실 자동 교대한다.
  // 상세=checkVersionSkew(감지·배지 멱등·자동 교대·1회 능동 안내). 배지는 부가 기능이라 실패해도 시작 무영향.
  void checkVersionSkew();
  setInterval(() => void checkVersionSkew(), 5 * 60_000);

  await listen("daemon-event", (e) => onDaemonEvent(e.payload as Record<string, unknown>));
  // 0153-B: the install engine (unit A) emits this after it wrote ~/.cys/agent-cli-install.json with state "done".
  await listen("windows-path-repair-notice", ({ payload }) => {
    if (typeof payload === "string") {
      stickyToast("windows-path-repair", "system", "PATH", payload);
    }
  });
  await listen("agent-install-done", () => void claudeAutostartSoon());
  // ★0.14.43(GU): 「팀 직접 만들기」 단계 표지 — Tauri(allocate_dept_daemon)가 cys-dept 의 stderr `[cys-dept] @stage <키>` 줄을 읽는 즉시 올린다.
  //   진행 id 가 맞는 대기 탭의 '지금: …' 줄만 고친다(구 팩은 표지가 없다 — 이 이벤트가 안 오면 단계 줄 없이 경과만 보인다).
  await listen("dept-create-progress", (e) => onDeptCreateProgress(e.payload));

  // ── 파일 드래그&드롭 → 드롭한 pane의 PTY에 경로 주입(iTerm2 동작) ──
  // dragDropEnabled 기본 활성이라 Tauri가 OS 드롭을 가로채 tauri://drag-drop로 준다(HTML5 drop 미발화).
  // payload.position 단위는 플랫폼별(macOS·Linux 논리 px · Windows 물리 px) — 환산은 paneAtPointStrict→droppoint.ts.
  // 전역 listen은 target=Any라 창 라벨로 emit된 이 이벤트를 수신한다
  // (검증: tauri 2.11 event/listener.rs match_any_or_filter — listener.target==Any면 emit 타겟 무관 매칭).
  // F2: 트리 드래그와 동일 파이프라인(injectPathsToPane) — 재검증·스트리밍 가드·@멘션 형식 공유.
  // 직격 실패 시 무동작+토스트(포커스 pane 폴백 오배달 금지).
  await listen("tauri://drag-enter", (e) => {
    const p = (e.payload ?? {}) as { position?: { x: number; y: number } };
    setOsDropTarget(paneAtPointStrict(p.position));
  });
  await listen("tauri://drag-over", (e) => {
    const p = (e.payload ?? {}) as { position?: { x: number; y: number } };
    setOsDropTarget(paneAtPointStrict(p.position));
  });
  await listen("tauri://drag-leave", () => setOsDropTarget(undefined));
  await listen("tauri://drag-drop", (e) => {
    setOsDropTarget(undefined);
    const p = (e.payload ?? {}) as { paths?: string[]; position?: { x: number; y: number } };
    const paths = p.paths ?? [];
    if (!paths.length) return;
    try {
      if (isDropDebugEnabled(localStorage.getItem("cysDropDebug")) && p.position) {
        const dpr = window.devicePixelRatio || 1;
        const css = dropPointToCss(p.position, dpr, DROP_PLATFORM);
        toast("feed", "드롭 진단", dropDebugDetail(p.position, dpr, DROP_PLATFORM, css));
      }
    } catch {
      // 저장소가 차단되어도 드롭 주입은 계속한다.
    }
    const rt = paneAtPointStrict(p.position);
    if (!rt) {
      if (panes.size > 0) toast("watchdog", "드롭 취소", "pane 위에 놓아야 삽입됩니다");
      return;
    }
    void injectPathsToPane(rt, paths);
  });

  // 바이너리 업데이트 진행률(install_update가 emit). chunk=이번 청크 바이트(누적 아님), total=전체(Option→null 가능).
  // ★재활성(오너 2026-07-15): promptBinaryPatch가 install_update를 다시 호출한다 — 이 리스너가
  //   "upd-bin" sticky 진행 토스트를 전담(backend install_update 주석과 짝).
  let updDownloaded = 0;
  await listen("update-progress", (e) => {
    const p = (e.payload ?? {}) as { phase?: string; chunk?: number; total?: number };
    const mb = (n: number) => (n / 1048576).toFixed(1);
    if (p.phase === "download") {
      if (p.chunk === undefined) {
        // chunk 없는 첫 download 이벤트 = 시작 신호 → 누적 카운터 리셋
        updDownloaded = 0;
        stickyToast("upd-bin", "feed", "⬇ 업데이트 설치", "다운로드 시작…");
        return;
      }
      updDownloaded += p.chunk;
      if (p.total && p.total > 0) {
        const pct = Math.floor((updDownloaded / p.total) * 100);
        stickyToast("upd-bin", "feed", "⬇ 업데이트 설치", `다운로드 중 ${mb(updDownloaded)} / ${mb(p.total)} MB (${pct}%)`);
      } else {
        stickyToast("upd-bin", "feed", "⬇ 업데이트 설치", `다운로드 중 ${mb(updDownloaded)} MB`);
      }
    } else if (p.phase === "drain") {
      stickyToast("upd-bin", "feed", "⬇ 업데이트 설치", "세션 정리 중…");
    } else if (p.phase === "handoff") {
      stickyToast("upd-bin", "feed", "⬇ 업데이트 설치", "재시작 준비 중…");
    }
  });

  // 무중단 팩 업데이트 진행 피드백(install_pack_update가 emit). ★app.restart 없음 — 세션 유지된 채 적용.
  await listen("pack-progress", (e) => {
    const p = (e.payload ?? {}) as { phase?: string };
    if (p.phase === "start")
      stickyToast("upd-pack", "feed", "🔄 무중단 적용 중", "서명검증 → 다운로드 → 원자적 팩 교체 → 노드 reinject…");
  });
  await listen("pack-incomplete", (e) => {
    const p = (e.payload ?? {}) as PackIncompletePayload;
    dismissToast("upd-pack");
    updState = { ...updState, pack: packAfterIncomplete(p, Date.now()) };
    renderUpdateAll();
    const warning = packIncompleteToast(p);
    toast("health", warning.title, warning.body);
  });
  await listen("pack-updated", (e) => {
    // ★통합 0.14.41(A4↔B2): A4 가 구 전역(updateAvailable·packUpdateAvailable)을 단일 updState 로
    // 대체하면서 `packUpdateAvailable = null;` 대입은 없앴다(그 변수 자체가 더 이상 없다) — B2 가
    // 추가한 `reinject_skipped` 필드만 타입에 살린다(아래에서 실사용 — '완료' 오판 방지).
    // ★(B-360 R3 · W1) 페이로드 타입은 updatenotice.ts 의 PackUpdatedPayload — `reinject_unknown` 포함.
    const p = (e.payload ?? {}) as PackUpdatedPayload;
    dismissToast("upd-pack"); // 진행 토스트를 내리고 아래 완료 토스트로 교대.
    // ★U9: 배지를 직접 만지지 않는다 — 상태만 바꾸고 보기에서 다시 그린다(본체 업데이트가 남아 있으면 '!').
    updState = { ...updState, pack: packAfterInstalled(p.pack_version ?? "", Date.now()) };
    renderUpdateAll();
    // degraded(reinject 일부 실패/보류/도달 미확인)면 '완료' 단정 회피 — 상세는 update-warning이 띄운다(모순 차단).
    // ★(B-360 R3 · W1) 문구 판정은 packUpdatedToast(updatenotice.ts · 순수) 하나 — 페이로드를 통째로 넘긴다.
    const done = packUpdatedToast(p);
    toast("watchdog", done.title, done.body);
  });
  // ★U9(R5): CLI 가 반영 없이 끝남(no-op) — "완료"라고 말하지 않는다. 브리지가 확인한 경우(disk_parse=ok ∧
  // disk ≥ remote)만 '이미 적용돼 있음', 아니면 '팩 상태 불명'(디스크 판독 실패도 CLI 는 no-op 로 끝난다).
  await listen("pack-uptodate", (e) => {
    const p = (e.payload ?? {}) as { confirmed?: boolean; disk_version?: string; remote_version?: string };
    dismissToast("upd-pack");
    updState = { ...updState, pack: packAfterUpToDate(p, Date.now()) };
    renderUpdateAll();
    if (p.confirmed === true)
      toast("watchdog", "ℹ 이미 적용돼 있음", `팩 ${p.disk_version ?? ""} — 반영할 것이 없습니다(이미 최신).`);
    else
      toast(
        "health",
        "팩 상태 불명",
        `설치된 팩 버전을 확인하지 못해 반영하지 않았습니다(디스크 ${p.disk_version ?? "?"} · 공개 ${p.remote_version ?? "?"}). Update 창에서 다시 확인하세요.`,
      );
  });
  await listen("update-warning", (e) => {
    const p = (e.payload ?? {}) as { message?: string };
    dismissToast("upd-pack"); // 진행 토스트를 내리고 아래 경고 토스트로 교대.
    toast("health", "⚠ 팩 일부 미각성", p.message ?? "디스크 팩은 갱신됐으나 일부 노드 reinject 보류/실패(라이브 유지).");
  });

  // (T4) 업데이트 후 조직 복원 진행(restore-progress·spawn_org_restore emit) — '직원 복귀 중' 가시화.
  // ★TCC 처방(오너 2026-07-15): macOS 폴더 권한 거부 감지 → 안내(EPERM 실사고 — CLI 자식은
  // 팝업 없이 조용히 거부되므로 GUI가 유일한 안내 주체다).
  // ★(0.14.41 · U14) 문구는 SOT(folderaccess.ts) — 두 문장(무엇이 막혔나 + 누르면 설정 열림).
  //   백엔드는 **쌓고 나서** emit 한다(PERM_WARNINGS). 평소 재시작에서는 백엔드 점검이 이 listen 보다
  //   먼저 끝나 emit 이 유실됐다(emit-before-listen · 반박 §1-2) — 그래서 listen 직후 한 번 당긴다.
  //   ★당김은 **await 하지 않는다**: 이 아래로 리스너 등록이 줄줄이 이어진다. 여기서 멈추거나 던지면
  //   그 뒤 화면 기능이 끊긴다(④). 같은 폴더 = 같은 토스트 id 라 emit·pull 이 겹쳐도 한 장이다.
  // ★(리뷰1 m7) emit(백엔드 push)과 pull(perm_warnings 당김)이 같은 경고를 둘 다 전할 수 있다
  //   (listen 이 emit 보다 먼저 붙은 기동). 같은 id 는 토스트 한 장이지만 stickyToast 는 호출마다
  //   recordAlarm 을 부르므로 그대로 두면 알람 탭에 같은 경고가 2건 쌓인다 — 이번 기동에 이미
  //   보인 폴더는 다시 recordAlarm/stickyToast 하지 않는다(폴더가 다시 막히는 다음 기동에는 재알림).
  const permWarningShown = new Set<string>();
  const showPermWarning = (payload: unknown): void => {
    const t = permWarningToast(((payload ?? {}) as { folder?: unknown }).folder);
    if (!t || permWarningShown.has(t.id)) return;
    permWarningShown.add(t.id);
    stickyToast(t.id, "health", t.title, t.detail, () => openPrivacySettings(t.target));
  };
  await listen("perm-warning", (e) => showPermWarning(e.payload));
  void invoke("perm_warnings")
    .then((list) => {
      if (Array.isArray(list)) list.forEach((w) => showPermWarning(w));
    })
    .catch(() => {
      /* 커맨드 부재(구 백엔드)·비-macOS — 안내 없음 · 부팅 무영향 */
    });
  // 완전 초기화 진행 이벤트 — sticky toast 본문을 단계 상세로 갱신(결과는 invoke 반환이 정본).
  await listen("reset-progress", (e) => {
    const p = (e.payload ?? {}) as { phase?: string; detail?: string };
    if (factoryResetting && p.detail) {
      stickyToast("factory-reset", "watchdog", "⟲ 완전 초기화 중", `[${p.phase ?? ""}] ${p.detail}`);
    }
  });

  const seenRestoreOutcomes = new Set<string>();
  await listen("restore-progress", function showRestoreProgress(e) {
    const p = (e.payload ?? {}) as { phase?: string; hq_result?: "command-completed" | "failed" | "unverified";
      fail?: number; unverified?: number; detail?: string; dept?: string; attempt_id?: string;
      outcomes?: Record<string, unknown>[]; replayed?: boolean; omitted?: number; omitted_failures?: number };
    if (p.phase === "replay" && Array.isArray(p.outcomes)) {
      for (const outcome of p.outcomes) showRestoreProgress({ payload: { ...outcome, replayed: true } });
      return;
    }
    const id = p.attempt_id;
    if (id && seenRestoreOutcomes.has(id)) return;
    const ack = () => {
      if (!id) return;
      seenRestoreOutcomes.add(id);
      if (seenRestoreOutcomes.size > 32) {
        const oldest = seenRestoreOutcomes.values().next().value;
        if (oldest !== undefined) seenRestoreOutcomes.delete(oldest);
      }
      void invoke("ack_restore_outcome", { attemptId: id }).catch(() => {});
    };
    // ★P1-3: 방금 조직을 지운 사용자에게 "직원 복귀 중"은 정반대 신호다. 리셋 진행/완료
    // 상태에서는 복원 토스트를 띄우지 않는다(복원 자체는 백엔드 판단이므로 표시만 억제).
    if (factoryResetting || resetCompleted) {
      // Suppressed terminal outcomes must not reappear after a reload.
      ack();
      return;
    }
    if (p.phase === "start") {
      stickyToast("restore", "feed", "👥 직원 복귀 중", "노드 세션 복원 중… (본부·부서)");
    } else if (p.phase === "done") {
      dismissToast("restore");
      const fail = p.fail ?? 0;
      const unverified = p.unverified ?? 0;
      const hqFailed = p.hq_result === "failed";
      const hqUnverified = !hqFailed && p.hq_result !== "command-completed";
      if (hqFailed || fail > 0) {
        const details = [
          hqFailed ? "본부 복원 시도 실패" : hqUnverified ? "본부 복원 결과 미확인" : "",
          fail > 0 ? `부서 복원 시도 실패 ${fail}` : "",
          unverified > 0 ? `부서 좌석 복원 결과 미확인 ${unverified}` : "",
        ].filter(Boolean);
        toast("health", hqFailed ? "⚠ 본부 복원 실패 포함" : "⚠ 직원 복귀 일부 실패", `${details.join(" · ")} — 직원 목록에서 확인하세요.`, undefined, p.replayed);
      } else if (hqUnverified || unverified > 0) {
        const details = [
          hqUnverified ? "본부 복원 결과 미확인" : "",
          unverified > 0 ? `부서 좌석 복원 결과 미확인 ${unverified}` : "",
        ].filter(Boolean);
        toast("watchdog", "직원 복원 결과 미확인", `${details.join(" · ")} — 직원 목록에서 확인하세요.`, undefined, p.replayed);
      } else {
        toast("watchdog", "직원 복원 절차 종료", "복원이 보고된 실패 없이 끝났습니다. 직원 좌석이 실제로 떴는지는 확인하지 못했습니다 — 직원 목록에서 확인하세요.", undefined, p.replayed);
      }
    } else if (p.phase === "error") {
      dismissToast("restore");
      toast("health", "복원 실패", p.detail ?? "노드 복원 실행에 실패했습니다.", undefined, p.replayed);
    } else if (p.phase === "overflow") {
      const failures = p.omitted_failures ?? 0;
      toast(failures > 0 ? "health" : "watchdog", "이전 복원 결과 요약",
        `이번 재표시에서 이전 복원 결과 ${p.omitted ?? 0}건의 상세를 생략했습니다. 그중 실패 보고 ${failures}건.`,
        undefined, p.replayed);
    } else if (p.phase === "skip" && p.detail && !p.dept) {
      // ★D5-b(2026-09-17 4라운드): 전건 보류(부서 레지스트리 판독 실패 · 삭제 기록 미조회)는 부서별 skip(dept 필드 有 ·
      //   done 집계로 충분)과 달리 사용자가 알아야 한다 — 종전엔 Rust 가 emit 해도 여기서 버려 무음이었다. 복원 1회당 최대 2건.
      toast("watchdog", "직원 복귀 일부 보류", p.detail);
    }
    ack();
  });

  // (T4) init-pack 실패 등 backend update-error 가시화 — 이제껏 UI 리스너 부재로 침묵하던 갭 해소.
  //   A6682: the failed init-pack itself comes as an onboard-notice now, further down.
  await listen("update-error", (e) => {
    const msg = typeof e.payload === "string" ? e.payload : "업데이트 후 처리 중 오류가 발생했습니다.";
    toast("health", "업데이트 경고", msg);
  });
  // ★(0.15.0 · 「스스로 해결」 M16 · RULINGS AG3) 지난 업데이트의 앱 안쪽 수정 보관 알림 — 윈도우는 설치 프로그램을 띄우고 곧바로 닫혀 그 자리에서
  //   못 알리고 보관소 안에 기록만 남긴다. 위 리스너가 붙은 **뒤** 한 번 당겨 기존 토스트로 보인다(넘겨받은 기록은 백엔드가 '보인 것'으로 바꾼다 —
  //   다시 오지 않는다). 기다리지 않는다(부팅 무영향) · 실패는 조용히 무시한다(구 백엔드엔 명령이 없다).
  void invoke("bundle_edits_pending_notices")
    .then((list) => {
      for (const raw of Array.isArray(list) ? list : []) {
        const n = (raw ?? {}) as { warn?: unknown; title?: unknown; body?: unknown };
        if (typeof n.title === "string" && typeof n.body === "string") toast(n.warn === true ? "health" : "watchdog", n.title, n.body);
      }
    })
    .catch(() => {
      /* 명령 부재(구 백엔드)·조회 실패 — 알림 없음 · 부팅 무영향 */
    });

  // Both update listeners are ready. Fetch any restore outcomes they missed.
  replayPendingRestoreOutcomes();

  // ★팀 기동 경고(적대검증 D-8): 마스터는 떴으나 cys boot가 팀(CSO·워커·리뷰어)을 못 세운 경우
  // (claude 미설치 등) 침묵하지 않고 안내 — 종전엔 실패를 삼켜 "팀 0개"를 사용자가 몰랐다.
  await listen("boot-warning", (e) => {
    const msg = typeof e.payload === "string" ? e.payload : "팀 기동에 실패했습니다.";
    stickyToast("boot-warn", "health", "팀 기동 경고", msg);
  });

  // ★T-0147-7 W4(B5·B16): 팀 부트 신호가 3등급으로 타입화됐다 — 경고(위) / 정보 / 경로 강등.
  // 종전엔 정상 상황(다른 boot 진행 중·부서 티켓 부재)도 '기동 실패' 경고로 나갔고(P3-B16 위경보),
  // 1차 경로 강등(python 부재 → cys boot 직접)은 **아무 신호도 없었다**(조용한 강등). 둘을 분리한다.
  // 두 토스트 모두 sticky 기본 TTL(60s)로 자동 소멸하고 알람 이력에 남는다(T-0147-3 계약 준수).
  await listen("boot-info", (e) => {
    const msg = typeof e.payload === "string" ? e.payload : "팀 기동 상태 안내입니다.";
    stickyToast("boot-info", "health", "팀 기동 안내", msg);
  });
  await listen("boot-degraded", (e) => {
    const msg =
      typeof e.payload === "string"
        ? e.payload
        : "팀 부트 1차 경로를 쓸 수 없어 직접 호출로 강등했습니다.";
    stickyToast("boot-degrade", "health", "팀 부트 경로 강등", msg);
  });

  // ★T2 안전모드(translocation/비정규 경로): 앱이 임시/비정규 위치에서 실행돼 데몬·launchd·팩 등록을
  // 전부 skip 한 경우(백엔드 조기 반환) 침묵하지 않고 설치 복구 절차를 sticky 로 안내한다. 이 경로에선
  // daemon-ready 가 오지 않아 상단바가 대기 상태로 남으므로, sticky 안내가 유일한 사용자 신호다.
  await listen("translocation-blocked", (e) => {
    const msg =
      typeof e.payload === "string"
        ? e.payload
        : "cys.app을 응용 프로그램(Applications) 폴더로 옮긴 뒤 다시 열어 주세요.";
    stickyToast("safe-mode", "health", "안전모드 — 설치 위치를 옮겨 주세요", msg);
  });

  // ★반쪽 번들 알림(ATOMIC-1 짝): 기동 자기점검과 **업데이트 설치 후 검증** 양쪽이 이 이벤트를 쏜다.
  // 후자는 재시작을 중단하고 이 안내를 띄운다 — 깨진 번들로 재시작하면 다음 기동을 Gatekeeper 가
  // 막아 사용자가 원인 없는 "손상되었기 때문에 열 수 없습니다"만 보게 되기 때문이다.
  // SEAL-DIAG 봉인 파손 emit 도 이 채널로 온다 — listen 등록 전에 나간 emit 은 위 start() 의
  // bundle_integrity pull 캐시 합산이 회수하고(F3 격차1), 여기 도착분과는 같은 토스트 id 로
  // dedupe 된다(stickyToast 같은 id 재호출 = 갱신 — 중복 토스트 없음).
  await listen("bundle-damaged", (e) => {
    const msg =
      typeof e.payload === "string"
        ? e.payload
        : "cys 설치본의 일부 구성요소가 빠졌습니다. 최신 DMG로 재설치해 주세요.";
    stickyToast("bundle-damaged", "health", "설치본이 온전하지 않습니다 — 재설치 필요", msg);
  });
  // ★[F3 재-pull] listen 등록 **직후** 1회 재-pull: start() 의 기동 pull 과 위 listen 등록
  // 사이 창에서 나간 emit 은 양쪽 다 놓친다(pull 이후·listen 이전 — emit-before-listen 의
  // 잔여 격차). 백엔드 캐시(SEAL_BROKEN_CACHE 합산 bundle_integrity)를 등록 직후 한 번 더
  // 읽어 그 창을 봉합한다. 같은 토스트 id("bundle-damaged")라 push/기동 pull 과 중복돼도
  // stickyToast dedupe 가 흡수한다(화면엔 한 줄). src-tauri 변경 불요 — 기존 커맨드 재사용.
  try {
    const damage = await invoke("bundle_integrity");
    if (typeof damage === "string" && damage) {
      stickyToast("bundle-damaged", "health", "설치본이 온전하지 않습니다 — 재설치 필요", damage);
    }
  } catch {
    /* 비-macOS·번들 밖 실행은 해당 없음 */
  }

  // ★W-4-c/d(R4-M1): 온보딩 안내 — 판정 불가로 자동 복구를 멈춤(상한 · 어느 파일이 왜 문제인지) · 빠진 훅을 다시 넣음.
  // 백엔드는 부팅 초기에 판정하므로 이 listen 등록보다 먼저 emit 할 수 있다(재설치 안내창이 떠 있는 동안 등) — 그래서
  // 백엔드가 먼저 쌓고 emit 하며, 여기서는 listen 을 걸고 **직후** 한 번 당긴다(bundle-damaged 의 F3 재-pull 과 같은 봉합).
  // 같은 kind 는 같은 토스트 id 라 push·pull 이 겹쳐도 한 줄이다.
  const showOnboardNotice = (n: unknown): void => {
    const { kind, message } = (n ?? {}) as { kind?: unknown; message?: unknown };
    if (typeof message !== "string" || !message) return;
    if (kind === "update-backup") { stickyToast("update-backup", "health", "이전 앱 사본을 보관했습니다", message); return; }
    if (kind === "capped") stickyToast("onboard-capped", "health", "Claude 설정 파일을 고쳐 주세요", message);
    else if (kind === "restored") stickyToast("onboard-restored", "health", "Claude 연결 설정을 다시 넣었습니다", message);
    // ★U15(0.14.41): 개발자 도구(CLT) 없는 맥 — 고장이 아니라 환경 안내(버전당 1회 · src-tauri DEVTOOLS_NOTICE_KIND 와 같은 문자열).
    else if (kind === "devtools-missing") stickyToast("onboard-devtools", "health", "개발자 도구 없이 동작 중입니다", message);
    // A6682: an update put missing rule files back; the text is the program's own sentence (src-tauri/src/init_pack_words.rs).
    else if (kind === "rules-filled") stickyToast("onboard-rules", "health", "자비스 규칙 파일을 채웠습니다", message);
    // A6682: the pack of an update could not be applied (src-tauri/src/main.rs maybe_apply_pending_update).
    else if (kind === "update-failed") stickyToast("onboard-update-failed", "health", "업데이트 경고", message);
    // It is up: only now the app lets go of it. A window that was reloaded before this line fetches it once more.
    if (kind === "update-failed") void invoke("onboard_notice_shown", { message }).catch(() => {});
  };
  await listen("onboard-notice", (e) => showOnboardNotice(e.payload));
  try {
    const notices = await invoke("onboard_notices");
    if (Array.isArray(notices)) notices.forEach((n) => showOnboardNotice(n));
  } catch {
    /* 커맨드 부재(구 백엔드) — 안내 없음 · 부팅 무영향 */
  }

  // 시작 시 + 6시간마다 백그라운드 업데이트 확인 (조용히 — 있으면 badge·toast)
  refreshUpdateState(true);
  setInterval(() => refreshUpdateState(true), 6 * 3600 * 1000);

  // 테스트 전용(패치 채널 E2E — 오너 2026-07-15): CYS_AUTOTEST_PATCH_INSTALL=1 env 기동이면 기동
  // 직후 패치 설치를 무클릭 자동 발화(Finder 런칭엔 env 부재 → 프로덕션 무영향). install_update가
  // 자체적으로 업데이트를 재확인하므로 updateAvailable 상태에 의존하지 않는다.
  (async () => {
    try {
      if ((await invoke("autotest_patch_install")) === true) {
        stickyToast("upd-bin", "feed", "⬇ 패치 설치(자동 테스트)", "패치 업데이트 확인·설치 중…");
        await invoke("install_update", { force: true });
      }
    } catch (e) {
      dismissToast("upd-bin");
      toast("health", "자동 테스트 패치 실패", String(e));
    }
  })();

  // ★W-2-d: 위 리스너 등록·업데이트 확인을 기다리는 사이 초기화가 끝났으면 레이아웃 복원을 하지 않는다.
  if (startHaltedByReset(info)) return;
  // Session restore (멀티마스터 F4): 저장본 먼저 로드(ws.socket 포함) → 부서 데몬 확보를 list 대조보다
  // 선행 → 소켓별 대조. 데몬 일시 미가동 ws는 보존(영구 삭제 방지, 검증 mustFix).
  try {
    const saved = JSON.parse(localStorage.getItem(LAYOUT_KEY) ?? "null");
    if (saved && Array.isArray(saved.workspaces)) {
      workspaces = saved.workspaces;
      groups = Array.isArray(saved.groups) ? saved.groups : []; // 06: 하위호환 — 옛 저장본엔 groups 없음
      activeWs = saved.active ?? 0;
      wsCounter = saved.counter ?? 1;
      groupCounter = saved.groupCounter ?? 1; // 06
      csoSideDone = saved.csoSide === 1; // ★S1 수정1: 표식 없는 저장본 = 아직 옮기지 않았다
    }
  } catch {
    workspaces = [];
    groups = []; // 06: 손상 저장본 폴백
  }
  // 여기까지 왔으면 저장본을 읽어 본 것이다(내용이 없거나 손상이어도 '읽었다'는 사실은 같다) —
  // 이제부터의 저장은 사용자의 배치를 덮는 것이 아니라 그 배치를 갱신하는 것이다.
  layoutLoaded = true;
  for (const ws of workspaces) ws.socket = ws.socket ?? undefined; // 하위호환 마이그레이션(기본 데몬)
  // ★U3(0.14.41) 구버전 저장본 1회 이관: 수동 표식 필드가 없던 시절의 탭은 **비율로 추정**한다 — 자동값(미지정·1/k·
  //   3/4·n/(n+1))만 있으면 자동 탭(기동 즉시 대표 1/3 로 고친다 · 반박 U3 D3), 사용자가 끈 비율이 하나라도 있으면
  //   수동 탭(재배치하지 않는다). 한 번 정해지면 boolean 으로 저장돼 다시 추정하지 않는다. 병합(배치)보다 **먼저** 한다.
  for (const ws of workspaces) {
    if (typeof ws.layoutManual !== "boolean") ws.layoutManual = looksManual(ws.tree);
  }
  // socket 1:1 수렴 + id 중복 제거(중복 탭 증식 차단) — 복원 적재 직후 단일 게이트.
  workspaces = normalizeWorkspaces(workspaces);
  // 카운터 보정: 신규 id/이름이 항상 기존 최댓값 초과하도록(중복·손상 저장본에도 강건)
  wsCounter = Math.max(wsCounter, 0, ...workspaces.map((w) => w.id)) + 1;
  // 06: 고아 그룹 청소 + groupCounter를 기존 최대 id+1로 보정(중복·손상 저장본에도 강건).
  groups = normalizeGroups(workspaces, groups);
  groupCounter = Math.max(groupCounter, 0, ...groups.map((g) => g.id)) + 1;

  // (order 8) 레지스트리 진실원 대조 — 죽은 socket이면서 레지스트리 미등록인 부서 ws는 유령(옛 테스트
  // 잔재·삭제된 부서)이므로 재-launch 안 하고 드롭. 조회 실패 시엔 보수적으로 전부 보존(기존 동작).
  let registered: Set<string> | null = null;
  // ★K2-05: 재-launch 부서명의 2차 진실원(소켓 역산 실패 시 레지스트리 키) — 표시명은 인자가 되지 않는다.
  let regDepts: Record<string, { socket?: string; display_name?: string }> | null = null;
  // ＋부서 자동화(패치5·§E-4): socket→display_name 맵 — 복원 시 부서 탭 표시명 회복(rename=표시명 레이어).
  const displayBySocket = new Map<string, string>();
  try {
    const reg = (await rpcT(invoke("list_depts"), T_REG)) as {
      depts?: Record<string, { socket?: string; display_name?: string }>;
    };
    regDepts = reg.depts ?? {};
    registered = new Set(
      Object.values(reg.depts ?? {})
        .map((v) => v?.socket)
        .filter((s): s is string => !!s),
    );
    for (const [dname, e] of Object.entries(reg.depts ?? {})) {
      // ★표시명이 없는 부서도 등재한다 — 아래 '등록 부서 탭 보장'이 표시명 유무에 좌우되면 안 된다
      // (표시명이 없으면 부서명으로 폴백). §E-4 표시명 복원은 아래에서 값이 있을 때만 쓴다.
      if (e?.socket) displayBySocket.set(e.socket, e.display_name ?? dname);
    }
  } catch (e) {
    // ★C2(2026-09-17 3라운드): list_depts 는 이제 판독 실패(cp949·손상 JSON)를 Err 로 낸다(부재만 빈 값). Err·타임아웃
    //   모두 registered=null = **전부 보존·드롭 0**(종전 보수 경로 그대로). 무음이던 실패에 사유 한 줄만 더한다.
    registered = null;
    toast(
      "watchdog",
      "부서 레지스트리를 읽지 못했습니다",
      `이번 기동은 부서 탭을 모두 보존하고 새 탭은 만들지 않습니다. 사유: ${String(e).slice(0, 300)}`,
    );
  }
  // ★WP-3 리바이버 게이트: base 데몬 dept 묘비 — 삭제-의도 부서 탭은 등재 여부와 무관하게 드롭
  // (reg_remove 무음 실패로 등재가 잔존해도 부활 차단). 조회 실패=null(보수적 보존 — 현행 거동).
  let deptTombs: Set<string> | null = null;
  try {
    deptTombs = new Set((await rpcT(invoke("dept_tombstones"), T_REG)) as string[]);
  } catch {
    deptTombs = null;
  }

  // ★존재 진실원 보강(2026-09-16 오너 실사고 수리): 저장본(localStorage)은 '배치 기억'이지
  // '존재 진실원'이 아니다. 본부(기본 데몬)와 레지스트리 등재(묘비 아닌) 부서는 저장본에 없어도
  // 탭을 만든다. 이 한 곳이 ①본부 탭 소실 ②저장본 유실·프로필 초기화 ③GUI 밖(CLI·에이전트)에서
  // 만든 부서를 모두 덮는다 — 셋 다 "데몬에는 있는데 화면에 없다"는 같은 병이다.
  // ★부서 데몬 확보 루프보다 **앞**에 둔다 — 여기서 새로 만든 부서 탭도 아래에서 데몬이 확보되고,
  //   그 아래 소켓 집계(sockets)에도 포함돼 입양까지 한 흐름으로 이어진다.
  // 계약: 본부 탭은 '닫을 수 있으나 재시작하면 반드시 돌아온다'(기본 데몬은 삭제 개념이 없고
  //       CEO·master 가 그 안에 산다). 부서 탭의 삭제 의도는 묘비가 계속 존중한다.
  // ★C1(2026-09-17 3라운드): 묘비 검사의 이름 해소기는 launch 와 **같은 것**이어야 한다(deptLaunchName —
  //   소켓 규약 파서 → 레지스트리 키). 파서만 쓰면 대문자 PIPE·레거시 파일경로형 소켓이 묘비를 비켜 가
  //   지운 부서가 되살아난다(deptlabel.ts restoreLaunchDecision 주석).
  for (const spec of missingKnownWorkspaces(
    workspaces,
    [...displayBySocket].map(([socket, label]) => ({ socket, label })),
    deptTombs,
    (socket) => deptLaunchName(socket, regDepts),
  )) {
    const ws: Workspace = { id: wsCounter++, name: spec.name ?? UNTITLED, tree: null };
    if (spec.socket) ws.socket = spec.socket;
    if (spec.socket) ws.autoCreated = true; // 회차 상한 대상(사용자가 연 적 없는 탭)
    // 저장본이 유실돼 부활한 부서 탭이 그룹을 잃으면, 그 부서가 유일 멤버였던 그룹은
    // normalizeGroups 의 '멤버 0 = 자동 해체'에 걸려 사라진다 — 배치 기억의 한 축을 복원이
    // 스스로 버리는 셈이다. 부서 그룹은 anchorSocket 을 들고 있으므로 그것으로 되붙인다.
    if (spec.socket) {
      const g = groups.find((gg) => gg.anchorSocket === spec.socket);
      if (g) ws.groupId = g.id;
    }
    workspaces.push(ws);
  }
  // ★재결속 뒤 한 번 더 정규화한다 — 위쪽 normalizeGroups 는 이 루프보다 **먼저** 돌아서,
  // 유일 멤버 부서 ws 가 저장본에서 빠진 그룹을 '멤버 0'으로 보고 이미 해체해 버린다.
  // 그러면 방금 되붙인 groupId 가 죽은 그룹을 가리켜 다음 정규화에서 조용히 지워진다.
  groups = normalizeGroups(workspaces, groups);

  // ★결측 고지(무음 금지): 묘비를 못 읽어 부서 탭을 만들지 않았다면 그 사실을 말한다.
  // 판정 자체는 옳지만(지운 부서 부활은 비가역), 사용자에게는 '부서가 또 사라졌다'로 보인다.
  if (deptTombs === null && displayBySocket.size > 0) {
    stickyToast(
      "tomb-unknown",
      "watchdog",
      "삭제 기록을 읽지 못했습니다",
      "지운 부서가 되살아나는 것을 막기 위해, 이번에는 부서 탭을 새로 만들지 않았습니다. 앱을 다시 켜면 다시 시도합니다(이미 열려 있던 부서 탭은 그대로입니다).",
    );
  }

  // ★탭을 먼저 세운다: 아래 데몬 왕복은 직렬이라 수십 초가 걸릴 수 있는데, 그 동안 사이드바까지
  // 비어 있으면 사용자는 '앱이 멈췄다'고 읽는다. renderWsTabs 는 pane 영역을 건드리지 않고
  // saveLayout 도 부르지 않으므로(= 저장본 무접촉) 이 시점에 안전하다.
  renderWsTabs();
  // ★복원 체인 총량 데드라인 — 여기서부터 잰다(위 레지스트리 조회까지는 짧고 상한이 있다).
  const restoreDeadline = Date.now() + START_BUDGET;

  // 부서 데몬 확보를 list 대조보다 선행 — 미가동이면 cys-dept launch. 실패해도(등록된) ws는 보존.
  const ghosts = new Set<number>();
  // 회차당 새 부서 데몬 자동 확보 상한(저장본에 있던 부서는 이 상한을 쓰지 않는다).
  const MAX_DEPT_LAUNCH_PER_START = 2;
  let launched = 0;
  let cappedLaunch = 0; // 회차 상한으로 미룸(제품이 의도적으로 조절)
  let budgetLaunch = 0; // 복원 예산 소진으로 미룸(그 기계의 데몬이 느리다 — 원인이 다르다)
  let unnamedLaunch = 0; // ★K2-05: 소켓·레지스트리 어디서도 부서명을 못 구함(표시명으로는 켜지 않는다)
  let tombUnknownLaunch = 0; // ★D2: 묘비 미조회(fail-closed) — 죽은 부서의 자동 launch 를 보류(탭은 그대로 둔다)
  let tombReapErrCount = 0; // ★G1: 묘비 부서 잔존 데몬 정리 실패 건수 — 토스트는 sticky id 하나로 **화면에 1개**
  let failedLaunch = 0; // ★C4-b: launch 자체가 실패(cys-dept 비0 · 타임아웃) — 탭은 보존, 사유는 아래 토스트 1회
  let firstLaunchErr: string | null = null; // 첫 실패 사유만(스팸 금지 · 같은 원인이면 한 줄로 충분하다)
  const deptWsList = workspaces.filter((w) => w.socket && !w.seat); // ★P17: a seat tab never starts a second launch of its socket
  for (let di = 0; di < deptWsList.length; di++) {
    const ws = deptWsList[di];
    // ★예산 검사는 **가장 비싼 루프**인 여기에도 있어야 한다. daemon_status(최대 10s)와
    // launch(최대 60s)는 부서마다 직렬이라, 죽은 부서가 여럿이면 이 루프 하나로 수 분이 간다 —
    // 그 동안 render() 에 도달하지 못해 화면이 비어 있다. 예산을 넘기면 남은 부서는 탭을 그대로
    // 둔 채(liveBySock 선-시드로 '판정 보류') 넘어가고, 다음 기동이 이어서 확보한다.
    if (Date.now() > restoreDeadline) {
      budgetLaunch += deptWsList.length - di; // 남은 개수만 정확히 센다(안내 문구가 거짓이 되지 않게)
      break;
    }
    // ★WP-3+R10: 묘비 검사를 생존 검사보다 **선행** — spawn_org_restore는 업데이트 후에만
    // 실행되므로(적대검증 보조 관찰), teardown 실패로 살아남은 묘비 데몬의 수렴 주체는 매 시작
    // 도는 이 루프다. 묘비면 탭을 드롭하고 잔존 데몬 정리를 **뒤에 남기지 않고 걸어 둔다**(아래).
    // 재생성 레이스 안전: 재생성 경로(allocate/create/launch)가 묘비를 선해소하므로 오드롭 없음.
    // ★C1(2026-09-17 3라운드): 묘비 검사와 아래 launch 가 **같은 이름**(소켓 → 레지스트리 키)을 본다 —
    //   판정은 deptlabel.ts restoreLaunchDecision(순수 · bun 핀)이고 여기는 배선뿐이다.
    const decision = restoreLaunchDecision({ socket: ws.socket, regDepts, tombstones: deptTombs });
    if (decision.reason === "tombstone") {
      // ★G1(2026-09-17 10라운드 · codex 5차 ①③ · opus 9R medium): **HEAD 의미론으로 되돌린다** —
      //   정리는 fire-and-forget(await 없음)이고 탭은 **즉시** 드롭한다. 8라운드는 여기서 stop 을
      //   `await rpcT(…, T_STOP)` 로 직렬화했는데 그 한 줄이 두 결함을 새로 만들었다:
      //   ① **경쟁 창** — 대기하는 최대 T_STOP(win 40s) 동안 사용자가 다른 빈 탭에서 [지금 켜기]로
      //      같은 부서를 되살릴 수 있다. launch 는 묘비를 해소하지만 이 루프는 기동 초에 읽은
      //      `deptTombs` 를 계속 쓰므로, 뒤늦게 도착한 stop 이 **방금 켠 부서**를 죽였다(codex 5차 ①).
      //   ② **기아** — 그 대기가 START_BUDGET 에서 빠진다. 묘비 탭 3개가 지연되면 살아 있는 부서는
      //      그 기동에 한 곳도 켜지지 않았다(HEAD 는 같은 입력에서 launch 1회 · codex 5차 ③).
      //   묘비는 **삭제 의도가 확정된 것**이라 탭을 남겨 둘 이유가 없다(사용자는 이미 지웠다).
      //   삭제 실패의 재시도 손잡이는 F3 의 **탭 닫기·그룹 삭제** 경로다 — 거기서는 stop 이 성공해야
      //   탭을 지운다. 여기서 정리에 실패한 잔존 데몬은 화면 주체가 사라지므로 **CLI 절차**로 넘긴다:
      //   아래 토스트가 **해소된 부서명**으로 `cys-dept down` 절차를 안내한다(★I1 · 이름을 못 구하면
      //   `cys-dept list` 부터 안내한다 · 레지스트리 손상 rc 10 이 유일한 실패 사유다).
      //   START_BUDGET 은 소모하지 않는다 — 이 분기에는 await 가 없다.
      ghosts.add(ws.id);
      // ★I1(2026-09-17 13라운드 · opus 11R major): 회수 문구에 넣는 이름은 **해소된 부서명**이다 —
      //   `ws.name` 은 표시명(`display_name ?? dname` · 한글 가능)이라 `cys-dept down <표시명>` 은
      //   validate_dept_name 에서 exit 2 로 거부된다(K2-05 가 회수 절차에서 되살아나던 자리다).
      //   판정을 만든 바로 그 입력으로 다시 해소하고, 못 구하면 null 을 넘겨 생성기가 `cys-dept list`
      //   절차로 갈라 준다(실행 불가능한 명령을 주지 않는다). 문구는 순수부가, 여기는 배선이다.
      const reapName = deptLaunchName(ws.socket, regDepts);
      invoke("stop_dept_daemon_by_socket", { socket: ws.socket }).catch((e) => {
        // ★기동당 1개의 토스트: sticky id 하나를 갱신한다(부서마다 새 토스트를 내면 폭주 · pushAlarm 도
        //   같은 id 를 대체하므로 이력도 1건이다). 건수는 실패가 도착할 때마다 정확히 올라간다.
        tombReapErrCount += 1;
        const reap = tombReapErrorToast({ count: tombReapErrCount, deptName: reapName, error: String(e) });
        stickyToast("tomb-reap-err", "watchdog", reap.title, reap.body);
      });
      continue;
    }
    let alive = false;
    let statusUnknown = false; // 타임아웃(무응답) — '죽었다'가 아니라 '모른다'
    try {
      const st = await rpcT(invoke("daemon_status", { socket: ws.socket }), T_STATUS);
      identBySock.set(ws.socket, daemonIdentOf(st)); // ★U2: 생존 검사 응답에서 세대를 읽는다(새 왕복 0)
      alive = true;
    } catch (e) {
      statusUnknown = String(e).includes("rpc timeout");
      alive = false;
    }
    if (alive) continue;
    // ★무응답은 재기동 사유가 아니다 — 살아 있는(그러나 느린·먹통인) 데몬에 rival launch 를 걸면
    // 중복 데몬·좌석 탈취로 번진다. 판정 불가면 탭만 보존하고 다음 기동에 다시 본다(fail-safe).
    if (statusUnknown) continue;
    // 죽은 socket + 레지스트리 미등록 → 유령 → 드롭(재-launch로 부활시키지 않음)
    // ★Windows named pipe 는 대소문자를 구분하지 않는다 — 바이트 일치로 보면 표기만 다른 같은
    // 부서를 '미등록 유령'으로 오판해 탭을 드롭한다. 탭 생성 쪽(missingKnownWorkspaces)과 같은
    // 술어를 써야 '만들지도 지키지도 않는' 어긋남이 생기지 않는다.
    if (registered && ws.socket && ![...registered].some((r) => sameSocket(r, ws.socket))) {
      ghosts.add(ws.id);
      continue;
    }
    // 등록된(또는 레지스트리 미조회) 부서 → 재-launch. ★시나리오4: rename으로 ws.name이 바뀌어도
    // socket(진짜 정체·불변)에서 원래 부서명을 역산해 호출 — '다른 소켓 새 데몬'이 원래 데몬을 고아화하지 않게.
    // ★W-3-b(R3-M1): 한 번 확인하고 루프를 돌지 않는다 — 부서 데몬을 띄우기 **직전**마다 초기화 진행·완료를 다시 본다
    // (위 daemon_status 를 기다리는 사이 초기화가 끝났을 수 있고, 그 뒤의 launch_dept_daemon 은 방금 멈춘 부서 데몬을
    // 다시 띄울 수 있다).
    if (startHaltedByReset(info)) return;
    // ★팬아웃 상한(2026-09-16 성찰 2회 · A① 폭주): `cys-dept launch` 한 번은 데몬 기동으로 끝나지
    // 않는다 — CEO 승격·티켓 발급·묘비 해소에 이어 **5역할 편성 기동**까지 부수효과로 착수한다.
    // 이번 판이 탭의 진실원을 레지스트리로 옮기면서, 등재만 돼 있고 한 번도 연 적 없는 부서까지
    // 이 루프에 들어온다. 부서 N개면 앱 기동 한 번에 최대 5N 좌석이 백그라운드로 뜬다.
    // 그래서 **저장본에 있던 부서**(사용자가 실제로 쓰던 탭)를 먼저 확보하고, 그 밖은 회차당
    // 상한까지만 확보한다. 남은 부서는 탭이 이미 있으므로 화면에서 사라지지 않고, 다음 기동이
    // 이어서 확보한다(저장본에 남으므로 그때는 '쓰던 탭' 우선순위로 올라간다).
    // ★K2-05(2026-09-17 한글 사용자명 감사): 표시명(ws.name)은 부서명 인자가 아니다 — 소켓 역산 → 레지스트리 키.
    //   한글 표시명이 `cys-dept launch` 로 흐르면 validate_dept_name 이 exit 2 로 거부해 탭이 빈 채 남았다.
    //   못 구하면 상한도 소모하지 않고 건너뛰되 아래에서 사유를 말한다(무음 생략 금지).
    const launchName = decision.launch;
    if (!launchName) {
      // ★D2(2026-09-17 4라운드 · codex 2차 ⑤): 묘비 결측(tombstone-unknown)은 '자동 launch 보류'다 — 탭도
      //   트리도 그대로 두고 이번 기동에 켜지만 않는다. 사유는 아래에서 1회(sticky · 같은 id 갱신).
      //   ⚠알려진 한계(G2 이후 · 티켓): 트리를 보존하므로 저장된 pane 이 있는 탭에는 idle 패널의 [지금 켜기]가
      //   나오지 않는다(그 버튼은 트리가 빈 탭에만 그려진다). 이 기동의 회복 경로는 앱 재기동 또는 탭 닫기다 —
      //   보류 탭에 수동 켜기 손잡이를 따로 주는 것은 별도 UX 작업이다(살아 있는 창을 지우는 대가보다 싸다).
      if (decision.reason === "tombstone-unknown") {
        tombUnknownLaunch += 1;
        // ★G2(2026-09-17 10라운드 · codex 5차 ②): 보류에서 **저장 트리를 비우지 않는다.** 8라운드는
        //   "여기까지 온 탭은 생존 검사가 사망을 확정했으니 저장 트리는 죽은 surface 다"를 근거로
        //   `ws.tree = null` 을 넣었는데, 그 전제가 틀렸다 — 생존 검사 실패는 **사망 확정이 아니다**.
        //   `daemon_status` 는 `rpc timeout` 만 '모른다'로 분류하는데(위 statusUnknown), Windows
        //   `ERROR_PIPE_BUSY(231)` 는 **살아 있는 데몬의 혼잡**이고 백엔드는 재시도 뒤 일반 오류로
        //   돌려준다(src-tauri/src/main.rs 의 연결 재시도). 그 두 번의 재시도는 Windows T_STATUS(20s)보다
        //   짧아 사망 분기로 떨어진다 — 그때 트리를 비우면 **살아 있는 pane 의 배치가 저장본에서 사라진다**
        //   (render() → saveLayout() 이 그 공백을 즉시 영속시킨다 · 비가역). 묘비를 못 읽어 자동 기동을
        //   보류하는 마당에 파괴적인 쪽으로 기울 이유가 없다: 탭도 트리도 그대로 두고 켜지만 않는다.
        //   대가는 죽은 데몬이었을 때 `surface:N (없음)` pane 이 남는 것이고(3초 입양 틱이 살아 있으면
        //   채운다), 그 경우의 손잡이는 탭 닫기다 — 아래 sticky 토스트가 그 둘을 안내한다.
        //   ★자동 재조회·재시도는 여전히 없다(타이머 0 · 회복은 앱 재기동 또는 탭 닫기).
      } else unnamedLaunch += 1;
      continue;
    }
    if (ws.autoCreated === true && launched >= MAX_DEPT_LAUNCH_PER_START) {
      cappedLaunch += 1;
      continue;
    }
    launched += 1;
    try {
      const info = (await rpcT(invoke("launch_dept_daemon", { name: launchName }), T_LAUNCH)) as { socket: string; socket_slug?: string };
      if (info.socket_slug && info.socket) socketForSlug.set(info.socket_slug, info.socket);
      if (info.socket) ws.socket = info.socket; // 재-launch된 실제 socket 반영(이후 집계·prune·병합 정합)
      // ★U2: 방금 띄운 데몬 — 기동 시각은 지금(빈 역할 칸 보류 대상), 세대는 모름(생존 판정 + 역할 충돌 검사로 본다).
      identBySock.set(ws.socket, { epoch: null, startedAtMs: Date.now() });
    } catch (e) {
      // 데몬 확보 실패 — 등록된 ws는 빈 채 보존(저장본 삭제 금지).
      // ★C4-b(2026-09-17 3라운드): 종전 `catch {}` 는 cys-dept 의 stderr(소켓 경로 상한 등 sock_len_diag 사유)를
      //   삼켰다 — '지금 켜기' 는 같은 사유를 토스트로 보여 주는데 자동 복원만 무음이었다. 첫 사유만 담아 두고
      //   루프가 끝난 뒤 **토스트 1회**로 낸다(부서마다 토스트를 내면 스팸 · 재시도는 하지 않는다 · 상한 무변경).
      failedLaunch += 1;
      if (firstLaunchErr === null) firstLaunchErr = `${ws.name}(${launchName}): ${String(e)}`;
    }
  }
  if (ghosts.size) workspaces = workspaces.filter((w) => !ghosts.has(w.id));
  dropOrphanSeatTabs(); // ★P17: a seat tab whose department is gone has no owner and no close control
  // 무음 생략 금지 — 왜 그 탭이 비어 있는지 사용자가 알아야 한다.
  // ★사유를 합치지 않는다: '제품이 일부러 조절했다'와 '이 기계의 데몬이 느리다'는 사용자가 할
  // 일이 다르다. 한 문구로 뭉치면 후자를 영영 모른 채 지나간다.
  if (cappedLaunch > 0) {
    toast(
      "watchdog",
      `부서 ${cappedLaunch}곳은 다음에 켭니다`,
      "한 번에 너무 많은 팀을 동시에 띄우지 않으려고 이번에는 미뤘습니다. 탭에서 [지금 켜기]를 누르거나 앱을 다시 켜면 준비됩니다.",
    );
  }
  if (budgetLaunch > 0) {
    toast(
      "watchdog",
      `부서 ${budgetLaunch}곳은 준비하지 못했습니다`,
      "데몬 응답이 느려 이번 기동에서는 시간 안에 켜지 못했습니다. 탭은 그대로 있으니 [지금 켜기]를 누르거나 앱을 다시 켜 주세요.",
    );
  }
  if (unnamedLaunch > 0) {
    // ★C4-a(2026-09-17 3라운드 · 렌즈 B): '레지스트리에도 없어' 는 **미조회**(list_depts 실패 · regDepts=null)와
    //   **미등재**(조회했는데 그 소켓의 항목이 없음)를 뭉갠 문구였다 — 전자는 사용자가 부서 목록을 봐도 부서가
    //   멀쩡히 있어 안내가 거짓이 된다. 두 사유는 할 일이 다르므로 갈라 말한다.
    toast(
      "watchdog",
      `부서 ${unnamedLaunch}곳은 이름을 확인하지 못했습니다`,
      regDepts === null
        ? "탭의 소켓이 부서 규약과 맞지 않는데 부서 레지스트리(depts.json)를 읽지 못해 이름을 대조할 수 없었습니다(미등재가 아닙니다 · 표시명으로는 켜지 않습니다). 탭은 그대로 두었으니 앱을 다시 켜거나 [지금 켜기]를 눌러 주세요."
        : "탭의 소켓이 부서 규약과 맞지 않고 레지스트리에도 등재돼 있지 않아 켜지 않았습니다(표시명으로는 켜지 않습니다). 탭은 그대로 두었으니 부서 목록(cys-dept list)을 확인해 주세요.",
    );
  }
  if (tombUnknownLaunch > 0) {
    // ★D2: 위 '새 탭 미생성' 고지와 **같은 id** 의 sticky 토스트를 갱신한다 — 두 사유가 한 기동에 겹쳐도 화면에는 1개.
    // ★G2(10라운드): 문구가 동작을 따라간다 — 이제 **트리를 비우지 않으므로** 빈 탭의 [지금 켜기]가
    //   나오지 않는다(저장된 창이 그대로 그려진다). 이 기동의 회복 경로는 '앱 다시 켜기' 또는 '탭 닫기'
    //   둘뿐이고, 없는 손잡이를 안내하면 그 자체가 거짓말이다.
    stickyToast(
      "tomb-unknown",
      "watchdog",
      "묘비 조회 실패로 자동 기동을 보류했습니다",
      `삭제 기록(묘비)을 읽지 못해, 지운 부서가 되살아나는 것을 막으려고 이번에는 부서 탭을 새로 만들지 않았고 꺼져 있던 부서 ${tombUnknownLaunch}곳도 자동으로 켜지 않았습니다. 탭과 저장된 창 배치는 **그대로 두었습니다**(생존 검사 실패가 곧 사망은 아니라, 살아 있는 창을 잃지 않으려고 보존합니다). 이번 기동에서 자동으로 다시 시도하지는 않습니다 — 앱을 다시 켜거나, 그 부서가 필요 없으면 탭을 닫으세요.`,
    );
  }
  if (failedLaunch > 0) {
    // ★C4-b: 자동 복원의 launch 실패 사유를 한 번만 말한다(종전 무음). 탭은 보존됐고 [지금 켜기] 로 재시도할 수 있다.
    const why = (firstLaunchErr ?? "").slice(0, 400);
    toast(
      "watchdog",
      `부서 ${failedLaunch}곳을 켜지 못했습니다`,
      `탭은 그대로 두었습니다 — [지금 켜기]를 누르면 다시 시도합니다. 첫 실패 사유: ${why}`,
    );
  }

  // 소켓별 live 집계 — 데몬 미응답(ok=false) 소켓은 판정 보류(죽은 pane 제거 스킵, ws 보존).
  const sockets = [...new Set(workspaces.map((w) => w.socket))];
  const liveBySock = new Map<
    string | undefined,
    {
      ids: Set<number>;
      ok: boolean;
      list: { surface_id: number; title: string; role?: string | null; agent?: string | null; exited?: boolean }[];
      // ★U2·U3: 산 좌석의 역할(데몬 surface.list 가 이미 보내는 필드 — 새 왕복 0)
      roles: Map<number, string | null>;
    }
  >();
  // ★전 소켓을 먼저 '판정 보류(ok:false)'로 시드한다 — 예산 소진으로 루프를 중단해도 항목이
  // **없는** 소켓이 생기지 않는다. 항목이 없으면 keepWorkspaceOnRestore 가 그 빈 트리 ws 를
  // 드롭해 버린다(= 이 판이 고치려던 바로 그 증상). '조회 안 함'과 '조회했는데 미응답'을
  // 구분하는 판정이라, 중단 시에는 후자로 떨어뜨리는 것이 옳다.
  for (const sk of sockets) liveBySock.set(sk, { ids: new Set(), ok: false, list: [], roles: new Map() });
  for (const sk of sockets) {
    if (Date.now() > restoreDeadline) break; // 예산 소진 — 나머지는 보류 상태 그대로 두고 화면을 먼저 세운다
    try {
      // ★F-01: 상한(T_LIST)이 이 원 호출을 포기해도 원 호출 자체는 계속 돈다 — 그 끝점의 소유를 3초 틱의 목록 운반에 넘겨, 첫 주기 디스패치가
      //   같은 끝점에 둘째 원 호출을 얹지 않게 한다(실제로 끝날 때 그 자신의 소유만 풀린다). 이 응답의 데이터는 종전대로 복원만 쓴다.
      const r = (await rpcT(invoke("list_surfaces", { socket: sk }), T_LIST, (original) => listTransport.adoptStartup(sk, original))) as {
        surfaces: { surface_id: number; title: string; role?: string | null; agent?: string | null; exited: boolean }[];
      };
      const liveList = r.surfaces.filter((s) => !s.exited);
      liveBySock.set(sk, {
        ids: new Set(liveList.map((s) => s.surface_id)),
        ok: true,
        list: liveList,
        roles: new Map(liveList.map((s) => [s.surface_id, s.role ?? null] as [number, string | null])),
      });
    } catch {
      liveBySock.set(sk, { ids: new Set(), ok: false, list: [], roles: new Map() });
    }
  }

  // ★U2(0.14.41) 역할 결속 준비 — 아래 죽은 칸 제거(deadLiveSids) **앞**에서, 역할을 기억한 죽은 칸을 **구멍**
  //   (음수 sid · 같은 자리·같은 비율)으로 바꾼다. 재부팅으로 데몬 세대가 바뀌었으면 옛 sid 는 살아 보여도 전부 죽은
  //   것(sid 재사용 방어 · 반박 U2 §3-1), 세대를 모르면 생존 판정 + 기억 역할 충돌 검사로 본다. 데몬이 젊으면(기동 후
  //   grace 미만) 새로 생긴 구멍을 기한까지 보류 표시하고, 늙었으면(앱을 늦게 켬) 곧바로 접는다(반박 U2 major ⓒ).
  //   실패하면 그 탭은 종전 경로(아래 deadLiveSids)로 — 역할 기억만 잃는다.
  const restoreNow = Date.now();
  let holeSeq = nextHoleSid(workspaces.map((w) => w.tree));
  for (const ws of workspaces) {
    const lb = liveBySock.get(ws.socket);
    if (!lb || !lb.ok) continue;
    try {
      const ident = identBySock.get(ws.socket);
      const gen = generationChanged(ws.daemonEpoch, ident?.epoch ?? null);
      const until = reserveDeadline(ident?.startedAtMs ?? null, restoreNow, ROLE_SLOT_GRACE);
      const sock = ws.socket;
      ws.tree = restoreTree(ws.tree, {
        genChanged: gen === true,
        isLive: (x) => lb.ids.has(x),
        liveRole: (x) => (lb.roles.has(x) ? lb.roles.get(x) : undefined),
        roleConflictIsDead: gen === null,
        allocHole: () => {
          const h = holeSeq--;
          if (until !== null) holeUntil.set(paneKey(h, sock), until);
          return h;
        },
      });
    } catch {
      /* 종전 경로 */
    }
  }
  // 죽은 pane 제거 — 데몬 미응답 소켓의 ws는 건드리지 않는다(일시 미가동=영구삭제 방지).
  const activeWsId = workspaces[activeWs]?.id;
  for (const ws of workspaces) {
    const lb = liveBySock.get(ws.socket);
    if (!lb || !lb.ok) continue;
    // ★복원 시점의 술어는 `deadLiveSids`(= live 에 없는 것 전부)다. 3초 틱의 `ghostSids`
    // (= 데몬이 기록조차 모르는 것)와 **의도적으로 다르다** — 왜 달라야 하는지는 wsreconcile.ts
    // 의 두 함수 머리말에 있다(복원 시점엔 종료 pane 을 보여 줄 런타임이 없다). 술어 자체는
    // 두 경우 모두 그 모듈 한 곳에만 있다.
    for (const sid of deadLiveSids(collectSids(ws.tree), lb.ids)) {
      ws.tree = ws.tree ? replaceNode(ws.tree, sid, () => null) : null;
    }
  }
  // 안 A: 부서 ws는 tree:null(빈 셸 미생성)로 저장될 수 있다 — 데몬이 살아있고 입양할 live surface가
  // 있으면(master 등) 드롭하지 말고 보존한다. 아래 입양 루프(병합)가 그 surface로 tree를 채운다.
  // master 자동기동 제거 후: 비활성 부서가 재-launch로 surface 0개로 올라와도 데몬이 살아있으면(ok===true)
  // 드롭하지 말고 보존한다 — 아래 빈-tree 충전 루프가 plain 셸로 채운다(비활성 부서 탭 소실 방지).
  // ★대칭 수리(2026-09-16): 종전 마지막 줄은 `ws.socket != null && lb?.ok === true` 였다 —
  // 본부(socket=undefined)만 예외 없이 드롭돼, 데몬이 새 id 로 되살린 5노드가 붙을 탭을 잃었다.
  // 판정의 정본은 wsreconcile.keepWorkspaceOnRestore 이고(유닛 테스트가 고정), 여기는 배선이다.
  workspaces = workspaces.filter((ws) => keepWorkspaceOnRestore(ws, liveBySock.get(ws.socket)));
  // 구버전 자동 번호 이름("ws N")은 미정 표시로 이행
  for (const ws of workspaces) {
    // ★S1 수정3(판정 02): 주인이 직접 정한 이름(nameByUser)은 모양이 자리표시와 같아도 손대지 않는다. 표식이 없는
    //   워크스페이스는 종전 추정 그대로다(아래 두 규칙).
    if (ws.nameByUser === true) continue;
    if (/^ws \d+$/.test(ws.name)) ws.name = UNTITLED;
    // §E-4: 부서 탭 표시명 복원 — 표시명이 비었거나(미정·dept-N 번호) 레지스트리에 display_name 이 있으면
    // 그 표시명으로 회복. 사용자가 의미있게 rename 한 이름(레지스트리와 다른 값)은 덮지 않는다.
    if (ws.socket) {
      const disp =
        displayBySocket.get(ws.socket) ??
        [...displayBySocket].find(([sock]) => sameSocket(sock, ws.socket))?.[1];
      if (disp && (ws.name === UNTITLED || ws.name === "…" || /^dept-\d+$/.test(ws.name))) {
        ws.name = disp;
      }
    }
  }
  // ★이 세 줄은 이제 **그물이지 보장이 아니다.** '본부 탭이 반드시 있다'는 보장은 위쪽
  // missingKnownWorkspaces 가 만든다(그 뒤로는 socket 없는 ws 가 항상 1개 이상이고, 그래서
  // keepWorkspaceOnRestore 도 그것을 버리지 않는다). 여기가 참이 되면 그 보장이 깨졌다는 뜻이다 —
  // 지우지 않고 남겨 두되, 다음 사람이 '보장이 여기 있다'고 오해하지 않도록 못박아 둔다.
  if (workspaces.length === 0) {
    workspaces = [{ id: wsCounter++, name: UNTITLED, tree: null }];
  }
  const restoredIdx = workspaces.findIndex((ws) => ws.id === activeWsId);
  activeWs = restoredIdx >= 0 ? restoredIdx : Math.min(activeWs, workspaces.length - 1);

  // pane 런타임 생성 + 고아(레이아웃에 없는 살아있는 surface)는 같은 소켓 ws에 병합.
  // ★U2·U3(0.14.41): 고아는 입양 우선순위(master 먼저) 순으로 ① 같은 역할 구멍(= 재부팅 전 그 칸)에 **결속** →
  //   ② 없으면 대표 1/3 규칙(placeSeat). 붙일 탭은 master 가 있는 탭 우선(소켓의 첫 탭이 CEO 탭이 아닐 수 있다 ·
  //   반박 U2 §3-3). adoptSeat 는 전역 함수 — 어떤 실패도 종전 오른쪽 부착으로 떨어진다(좌석은 반드시 붙는다).
  for (const sk of sockets) {
    const lb = liveBySock.get(sk);
    if (!lb || !lb.ok) continue;
    const sockWs = () => workspaces.filter((w) => (w.socket ?? undefined) === (sk ?? undefined));
    // ★붙일 ws 가 없으면 pane 런타임도 만들지 않는다 — 종전에는 ws 없이도 makePane 이 불려
    // 화면 밖 고아 런타임(xterm·리스너)이 남았고, 그 런타임이 `panes.has` 게이트로 **같은 세션의
    // 재입양을 영구 차단**했다(실측 34개). 위 '존재 진실원 보강'으로 ws 는 늘 있지만, 이중 방어다.
    if (!sockWs().length) continue;
    const roleOf: RoleOf = (x) => (lb.roles.has(x) ? lb.roles.get(x) : undefined);
    const ordered = [...lb.list].sort((a, b) => seatPriority(a.role) - seatPriority(b.role) || a.surface_id - b.surface_id);
    for (const s of ordered) {
      if (startHaltedByReset(info)) return; // ★W-3-b(R3-M1): pane 을 붙이기 전마다 초기화 진행·완료를 다시 본다
      await makePane(s.surface_id, s.title, sk);
      if (sockWs().some((w) => collectSids(w.tree).includes(s.surface_id))) continue;
      const cands = sockWs().filter((w) => !w.seat); // ★P17: an adopted row lands in an ordinary tab; a Codex row is then moved by extractCodexToSeatTabs
      const plan = adoptSeat(cands, sk, s.surface_id, s.role ?? null, roleOf);
      if (!plan) {
        destroyPaneRuntime(s.surface_id, sk); // 붙일 탭이 없다(전부 준비 중·삭제 중) — 고아 런타임을 남기지 않는다
        continue;
      }
      const ws = cands[plan.idx];
      ws.tree = plan.tree;
      if (plan.boundHole != null) holeUntil.delete(paneKey(plan.boundHole, sk));
      ws.autoCreated = undefined; // pane 이 붙었다 = 이제 '쓰는 탭'(다음 기동 상한 면제)
    }
    // ★U2 구멍 위생(역할 하나에 칸 하나 · 상한) — 실패해도 병합은 끝났다.
    try {
      const same = sockWs();
      const tidy = tidyHoles(
        same.map((w) => w.tree),
        roleOf,
      );
      same.forEach((w, i) => (w.tree = tidy[i]));
    } catch {
      /* 위생만 건너뛴다 */
    }
    // ★U2: 이 소켓 트리의 양수 sid 는 이제 지금 세대의 것이다 — 다음 기동의 세대 비교 기준(모르면 undefined).
    const ident = identBySock.get(sk);
    for (const w of sockWs()) w.daemonEpoch = ident?.epoch ?? undefined;
  }
  pruneHoleUntil();
  // ★P17: a live Codex seat that already sits in a split (saved layout, or just adopted above) moves to its own seat tab - a tree edit before any
  //   mount: no runtime function, no RPC. The S5 pass below then re-anchors the department tab that lost the pane.
  extractCodexToSeatTabs(new Map([...liveBySock].map(([sk, lb]) => [sk, lb.ok ? lb.list : []] as const)));
  // ★U3 S5(0.14.41 · 반박 U3 D3·M5): 구버전 저장본(대표 1/4·1/8)을 **기동 즉시** 1/3 로 — 좌석이 늘지 않아도 약속이
  //   눈에 보인다(업데이트 뒤 앱만 재시작하면 좌석이 늘지 않는다). 수동 탭은 건드리지 않는다. 실패하면 원 트리
  //   (anchorHeadSafe) — 복원의 나머지 단계(빈 탭 충전·부서)를 막지 않는다.
  // ★S1 수정1(오너 2026-11-22): 표준 모양이 바뀌었다 — CSO 는 대표 칸을 떠나 리뷰어 열 맨 아래에 선다. 자동 탭은
  //   아래 anchorHeadSafe 가 매 기동 새 모양으로 세운다(구버전 저장본도 여기서 옮겨진다). **수동 탭**은 주인이 정한
  //   배치라 다시 짜지 않지만, 이 판 이전에 저장된 것이면 CSO 한 칸만 **한 번** 옮긴다(moveCsoToSide — 나머지 칸과
  //   끌어 둔 비율은 그대로). 한 번 했다는 표식(csoSideDone)은 saveLayout 이 저장본에 남긴다.
  // ★S1 M3(R6): 표식은 이관이 남은 수동 탭이 **하나도 없을 때만** 선다 — 남았는지는 csoMovePending 이 답한다(seatlayout.ts).
  let csoSideLeft = false;
  for (const ws of workspaces) {
    if (!ws.tree) continue;
    const lb = liveBySock.get(ws.socket);
    const roles = lb && lb.ok ? lb.roles : null;
    const roleOf: RoleOf = (x) => (roles && roles.has(x) ? roles.get(x) : undefined);
    if (ws.layoutManual) {
      if (!csoSideDone) ws.tree = moveCsoToSide(ws.tree, roleOf);
      if (csoMovePending(ws.tree, roleOf)) csoSideLeft = true;
      continue;
    }
    ws.tree = anchorHeadSafe(ws.tree, roleOf);
  }
  if (!csoSideLeft) csoSideDone = true;
  // ★W-2-d: newSurface 직전 — 초기화가 끝난 앱의 죽은 데몬에 surface 를 만들지 않는다.
  if (startHaltedByReset(info)) return;
  // master 자동기동 제거 후: 데몬은 살아있으나(ok===true) 입양할 surface가 0개인 부서 ws(비활성 부서가
  // 재-launch된 경우)는 위 병합 루프가 못 채운다 — plain 셸 1개로 충전해 빈 탭 소실/고아 placeholder 방지.
  for (const ws of workspaces) {
    // 충전도 부서 수만큼 직렬이다(T_NEW 15s·Win 30s) — 예산을 넘기면 나머지는 빈 탭으로 두고
    // 화면을 먼저 세운다(그 탭은 안내 패널이 채우고, 3초 틱이 노드를 입양한다).
    if (Date.now() > restoreDeadline) break;
    // ★대칭: 종전 `ws.socket == null` 제외 조항을 걷어냈다 — 본부 탭도 입양할 노드가 없으면
    // plain 셸로 채운다. 없으면 본부 탭이 빈 화면(tree:null)으로 남는다(신규 설치의 기본 모습과 동일).
    // ★U2: '빈 탭' = 산 칸이 0 개(구멍만 남은 탭 포함 — 반박 U2 major ⓑ: 보류가 셸을 막지 않는다).
    if (ws.seat || collectSids(ws.tree).length || liveBySock.get(ws.socket)?.ok !== true) continue; // ★P17: a seat tab never gets a plain shell
    // ★W-3-b(R3-M1): 매 newSurface 앞에서 다시 본다 — 루프 앞 한 번의 확인으로는 루프 도중 끝난 초기화를 못 보고,
    // 그 뒤의 newSurface 는 죽은 데몬에 surface 를 요청해 빈 화면을 남긴다.
    if (startHaltedByReset(info)) return;
    // ★한 탭의 셸 생성 실패가 start() 전체(=다른 탭 전부)를 중단시키지 않게 격리한다.
    // 실패하면 빈 탭으로 남고 3초 틱이 노드를 입양하거나 다음 기동이 재시도한다.
    try {
      const sid = await newSurface(null, ws.socket, T_NEW);
      ws.tree = placeSeatSafe(ws.tree, sid, bareSeat(sid), !!ws.layoutManual); // ★U2: 기억 칸(구멍)은 지우지 않고 곁에 붙인다
    } catch {
      /* 다음 틱·다음 기동에서 재시도 */
    }
  }
  const home = current(); // ★P17 U3: the tab from before the wait; the owner may choose another tab while the shell is made
  if (!current().seat && !collectSids(current().tree).length) { // ★P17: a seat tab never gets a plain shell
    // 복원 시 current()가 미응답(ok===false) 부서 ws일 수 있다(필터의 ok===false 절로 보존·activeWs가 선택,
    // 충전 루프는 ok!==true라 스킵) — 죽은 부서 socket에 newSurface하면 backend가 reject해 복원이 깨진다.
    // 기본 데몬(socket undefined·상시 가용)으로 폴백해 빈 화면/미처리 rejection을 막는다(정상 경로 불변).
    // ★두 호출 모두 상한을 통과한다(blocker 수리 2026-09-16): 종전엔 여기만 상한이 없어서
    // **먹통 부서 탭이 활성 탭이면** create_surface 에서 영원히 대기했고, render() 도 started=true 도
    // 못 가 화면이 통째로 백지가 됐다 — 이 커밋이 고치려던 바로 그 시나리오가 여기로 새어 있었다.
    // 둘 다 실패하면 **빈 탭으로 두고 진행한다**: 빈 탭은 백지보다 낫고, 3초 틱이 뒤를 받는다.
    if (startHaltedByReset(info)) return; // ★W-3-b(R3-M1): newSurface 앞 재확인
    try {
      const nsid = await newSurface(null, current().socket, T_NEW);
      if (workspaces.includes(home) && !home.seat) home.tree = placeSeatSafe(home.tree, nsid, bareSeat(nsid), !!home.layoutManual);
    } catch {
      if (startHaltedByReset(info)) return; // ★W-3-b: 첫 시도가 실패하는 사이 초기화가 끝났을 수 있다
      // ★F2(8라운드): 기본 데몬 폴백은 **본부 탭에만** 적용한다. 부서 탭에 기본 데몬 셸을 붙이면 pane 키
      //   (sid+socket)가 그 탭의 socket 과 어긋나 화면에 붙지 못하고(renderNode 가 `surface:N (없음)` 만
      //   그린다) 그 surface 는 보이지 않는 채 남는다 — 죽은 부서 탭은 빈 트리로 두면 idle 패널
      //   ('지금 켜기')이 받는다(백지가 아니다).
      if (!home.socket) {
        try {
          const hsid = await newSurface(null, undefined, T_NEW);
          if (workspaces.includes(home) && !home.seat) home.tree = placeSeatSafe(home.tree, hsid, bareSeat(hsid), !!home.layoutManual);
        } catch {
          /* 기본 데몬까지 실패 — 빈 탭으로 두고 render 로 진행한다(백지 금지) */
        }
      }
    }
  }
  render();
  const first = collectSids(current().tree)[0];
  if (first != null) setFocus(first);
  void claudeAutostartSoon(); // 0153-B: after the agent-CLI install, start Claude once in the first plain terminal
  refreshFeed();
  started = true; // 복원 완료 — 이 시점부터 인터벌 자동 입양 허용
  // ★부서 push 구독 보장(멱등): 앱이 뜰 때 **이미 살아 있던** 부서 데몬은 종전에 이벤트 포워더가
  // 붙지 않았다(포워더는 launch_dept_daemon 경로와 Control Center '작업' 탭 진입에서만 걸렸다).
  // 그러면 그 부서의 surface 종료·reap 이벤트가 UI 에 오지 않아 죽은 pane 이 세션 내내 남는다.
  // 화면이 실제 상태를 따라가려면 복원 직후 한 번 보장해야 한다(FORWARDERS 집합이 중복을 막는다).
  invoke("ensure_dept_forwarders").catch(() => {});
  refreshPaneTitles();
  // 사이드바 노드 신호(B3): 시작 1회 + 10s idle 폴백(이벤트 구동은 onDaemonEvent에서). CC 5s 폴링보다 가벼움.
  refreshSidebarStatus();
  setInterval(refreshSidebarStatus, 10000);
  // ★AUTOINSTALL-A(0.15.3): 복원이 끝난 **뒤** CLI 설치 동의 화면 — await 하지 않는다(실패·거절·설치가 기동을 막지 않는다).
  //   다른 모달(새로 시작 심문 등)이 떠 있으면 열지 않는다(agentInstallAutoFlow 안의 판정). 상단 [CLI 설치] 로 언제든 다시 연다.
  void agentInstallAutoFlow(invoke, listen);
}

/// ★(0.14.43 · J2) 재시작 뒤 1회 판정 pull — 인앱 업데이트를 눌렀는데 설치되지 않은 채 앱이 다시 열렸으면(윈도우 스마트 앱 컨트롤 차단 등)
/// 한 번 알린다. 백엔드 `update_attempt_report` 가 설치 직전의 '시도 기록'을 읽어 판정한다 — 설치됐거나 기록이 없으면 null(무음).
/// 설치기가 아직 도는 중일 수 있으면(pending) `wait_secs + 5` 초 뒤 **한 번만** 다시 당긴다 — 타이머 1개 · 그때도 보류면 더 하지 않는다
/// (재귀·반복 없음). 응답의 해석(알림·재시도·무시)은 순수 함수 planUpdateAttemptReport 가 한다. 조회 실패는 전부 조용히 무시한다 —
/// 이 알림 때문에 부팅이 막히거나 어긋나지 않는다(기동 pull 의 try/catch 관례).
/// (정의는 start() 바로 아래다 — 호출은 start() 안, 설치본 무결성 pull 바로 뒤.)
async function pullUpdateAttemptReport(): Promise<void> {
  try {
    let plan = planUpdateAttemptReport(await invoke("update_attempt_report"));
    if (plan.kind === "retry") {
      const delayMs = plan.delayMs;
      await new Promise<void>((res) => setTimeout(res, delayMs)); // 타이머 1개 — 재-pull 은 이 한 번뿐
      plan = planUpdateAttemptReport(await invoke("update_attempt_report"));
    }
    if (plan.kind === "notice") stickyToast(UPDATE_FAILED_TOAST_ID, "health", plan.title, plan.body); // 수명 10분·만료 배너 = toastttl.ts
  } catch {
    /* 구 백엔드·조회 실패 — 알림 없음 · 부팅 무영향 */
  }
}

// ---------- ui wiring ----------

document.getElementById("btn-new")!.addEventListener("click", actionNew);
document.getElementById("btn-split-h")!.addEventListener("click", () => actionSplit("row"));
document.getElementById("btn-split-v")!.addEventListener("click", () => actionSplit("col"));
document.getElementById("btn-equalize")!.addEventListener("click", actionEqualize);
document.getElementById("btn-close")!.addEventListener("click", actionClose);
document.getElementById("btn-files")!.addEventListener("click", () => setFtOpen(!ftOpen));
document.getElementById("btn-ft-close")!.addEventListener("click", () => setFtOpen(false));
document.getElementById("btn-cc")!.addEventListener("click", () => setCcOpen(!ccOpen));
document.getElementById("btn-cc-close")!.addEventListener("click", () => setCcOpen(false));
document.getElementById("btn-cc-density")!.addEventListener("click", () =>
  applyCcDensity(ccDensity === "glance" ? "ops" : "glance"),
);
document.getElementById("btn-cc-glance-face")!.addEventListener("click", () =>
  applyGlanceFace(ccGlanceFace === "tasks" ? "live" : "tasks"),
);
// 셸 cys 설치/해제 — index.html에서 hidden으로 시작하고 macOS에서만 연다(D2 플랫폼 게이팅).
// Rust의 non-macOS Err 는 심층방어로 남아 있고, 이 줄은 "보이는데 안 되는 버튼"을 없애는 앞단이다.
// 요소 참조는 `?.`로 둔다 — 버튼이 다시 삭제되더라도(가역 계약) 모듈 로드가 통째로 죽지 않게.
if (IS_MACOS) {
  const cliBtn = document.getElementById("btn-install-cli");
  if (cliBtn) cliBtn.hidden = false;
  applyCliButtonView(); // 조회 전 기본 라벨(=HTML 초기값과 동일) 확정 — 상태는 CC 열 때 채운다
}
document.getElementById("btn-install-cli")?.addEventListener("click", async () => {
  const b = document.getElementById("btn-install-cli") as HTMLButtonElement | null;
  if (!b || b.disabled) return;
  // ★(I2) 클릭 분기는 **라벨을 만든 그 판정**을 그대로 쓴다. cliStatus.button 만 보면
  // '다시 설치'라고 적힌 버튼이 해제를 집행하는 창이 열린다(사용자가 본 것과 다른 행동).
  const wantUninstall = cliButtonIntent(cliStatus.button, cliLastInstall) === "uninstall";
  // ★(MAJOR-3 · 8R) 재진입 차단을 **첫 await 앞**으로 올린다.
  //
  // 예전에는 이 줄이 확인 모달 뒤에 있었다. 그래서 해제 경로만, 모달을 await 하는 동안 버튼이
  // 살아 있었다 — 오버레이(.modal-overlay · position:fixed·inset:0)가 **마우스**는 가리지만
  // 포커스는 방금 누른 이 버튼에 그대로 남고, 전역 키 핸들러는 수식키 없는 입력을 그냥 흘려보낸다
  // (이 파일 말미 `if (!mod) return`). 그래서 Enter/Space 한 번이면 핸들러에 다시 들어와 확인 창이
  // 둘 뜨고, 둘 다 승인하면 `uninstall_cli_from_path` 가 **동시에 두 번** 나간다(승격 프롬프트도 둘).
  // 설치 경로는 첫 await 가 invoke 라 원래도 막혀 있었지만, **같은 가드를 경로마다 다른 자리에
  // 두는 것** 자체가 이 어긋남의 원인이었다 — 자리를 하나로 통일한다.
  b.disabled = true; // in-flight 이중 진입 차단(확인 모달·승격 프롬프트가 떠 있는 동안)
  // 해제는 root 소유 심링크를 지우는 비가역에 가까운 행위 — 클릭 즉시 집행하지 않고 확인을 먼저 받는다.
  // alert()/confirm()은 이 WKWebView에서 억제된다는 실측(B-11)이 있어 순수 DOM confirmModal을 쓴다.
  // (I3②) 확인 창에 **현재 상태**를 함께 실어 준다 — 남의 파일 고지(notes)와 잔존 백업본(backups).
  // 문구를 읽어 분류하지 않는다: 분기의 근거는 두 배열의 길이뿐이고, 내용은 옮기거나(notes)
  // 경로에서 만든다(backups — 백엔드는 사실만, 표현은 UI 소유).
  if (wantUninstall) {
    // ★(MAJOR-2 · 7R) linkState 도 함께 넘긴다 — 확인 창에 실리는 백업본 줄이 '그 자리가 지금
    // 비어 있는가' 를 알아야 파괴적인 'sudo mv' 를 내지 않는다(자리가 차 있으면 명령 대신
    // "해제하면 앱이 되돌립니다" 라고 말한다).
    // ★(BLOCK-1 · 12R) 정확히는 **그 자리의 가장 최근 사본 한 줄에만** 그렇게 말한다. 같은 자리의
    // 옛 사본에는 되돌린다는 약속도, 옮기라는 명령도 붙지 않는다 — 되돌릴 자리가 하나뿐이라
    // 앱이 되돌리는 것도 하나뿐이기 때문이다(uninstallConfirmText 가 autoRestoredBackups 로 가른다).
    const c = uninstallConfirmText(cliStatus.notes, cliStatus.backups, cliStatus.linkState);
    if (!(await confirmModal(c.title, c.body, c.yes, c.no))) {
      // 취소 — 집행한 것이 없으니 재조회도 하지 않는다(쓸데없이 로그인 셸을 띄우지 않는다).
      b.disabled = false;
      return;
    }
  }
  // ★(G2) 결과 알림은 **이 액션당 정확히 하나**다. 예전에는 여기서 결과 토스트를 내고, finally 의
  // 재조회가 곧바로 상시 고지 토스트를 또 냈다 — 백업이 일어난 설치 1클릭이 서로 다른 문장의
  // sticky 두 개(cli-install + cli-status-notes)로 같은 사실을 말했다. 계획을 들고 있다가
  // 재조회 뒤에 한 번만 낸다(그래야 접어 넣는 고지 줄이 **방금 재조회한 최신 사실**이 된다).
  let plan: ToastPlan | null = null;
  try {
    // 응답 판독은 read*Report(unknown → 계약 모양)가 한다 — `as T ?? {}` 캐스트로 모양을 가정하면
    // Rust 와 어긋난 채 조용히 통과한다(MAJOR-5 의 본체가 정확히 그 캐스트였다).
    if (wantUninstall) {
      const rep = readUninstallReport(await invoke("uninstall_cli_from_path"));
      // 해제가 실측으로 확인됐으면 설치 래치도 함께 푼다 — 지운 뒤에 '다시 설치'가 남으면
      // 그것 또한 라벨과 상태의 어긋남이다(래치는 잔상이지 상태가 아니다).
      if (rep.ok) cliLastInstall = null;
      // (R1) 남은 링크의 복구 명령('sudo rm <경로>')은 **UI 가 조립한다** — 백엔드는 5R 부터
      // 사실만 보낸다. 조립의 후보는 직전 상태 조회가 준 두 링크 경로이고, 그 값을 못 읽었으면
      // 빈 문자열이라 후보가 사라진다(없는 경로를 지목하지 않는다).
      plan = uninstallResultToast(rep, [cliStatus.cysLink, cliStatus.cysdLink]);
    } else {
      const rep = readInstallReport(await invoke("install_cli_to_path"));
      // installed 가 아니면(그림자화·확인 불가) 다음 라벨은 '해제'가 아니라 '다시 설치'다.
      cliLastInstall = normalizeInstallStatus(rep.status);
      plan = installResultToast(rep);
    }
  } catch (e) {
    // 실패(취소·승격 거부·Err)는 볼 것이 남은 결과다 — 60초 sticky 로 낸다.
    // ★실패도 같은 통로로 낸다(G1 대칭): 승격이 거부돼도 이미 옮겨진 원본이 남아 있을 수 있고,
    // 그 사실은 실패 알림에도 실려야 한다 — 실패 경로만 덜 말하면 그것이 곧 자기보고 미도달이다.
    plan = {
      category: "watchdog",
      title: wantUninstall ? "셸 cys 해제 실패" : "셸 설치 실패",
      body: String(e),
      sticky: true,
      id: wantUninstall ? UNINSTALL_TOAST_ID : INSTALL_TOAST_ID,
    };
  } finally {
    // (MINOR-11) 재조회를 **기다린 뒤** 활성화한다. fire-and-forget 이면 버튼이 먼저 살아나
    // 라벨이 아직 이전 상태(예: 방금 설치했는데 '설치')인 창이 열리고, 그 창에서 누르면
    // 사용자가 본 라벨과 다른 행동이 나간다. refreshCliInstallState 는 내부에서 삼키므로 throw 없음.
    // 단, 재조회가 영영 돌아오지 않는 환경(응답 없는 invoke)에서 버튼이 **영구 비활성**으로
    // 죽는 것은 더 나쁘다 — 3초 상한을 걸고 그 뒤에는 라벨이 늦더라도 버튼을 돌려준다.
    await Promise.race([
      // 액션 직후 1회 재조회로 라벨 갱신(폴링 아님). 상시 고지 토스트는 여기서 내지 않는다 —
      // 아래에서 결과 토스트 하나로 접어 넣는다(G2).
      // ★(MAJOR-3) force: 이 재조회만은 중복 억제를 건너뛴다 — CC 를 열 때 시작된 프로브가 아직
      // 떠 있으면 그 답은 **액션 이전의 사실**이라, 그것으로 대신하면 라벨·고지 줄이 낡는다.
      refreshCliInstallState({ notice: false, force: true }),
      new Promise<void>((resolve) => setTimeout(resolve, 3000)),
    ]);
    if (plan) showCliToast(withCliNotice(plan, cliNoticeLines(cliStatus)));
    b.disabled = false;
  }
});
document.querySelectorAll("#cc-tabs .cc-tab").forEach((b) =>
  b.addEventListener("click", () => setCcTab((b as HTMLElement).dataset.view as typeof ccTab)),
);
document.getElementById("btn-cc-trash-delete")?.addEventListener("click", () => void trashDeleteFlow());
document.querySelectorAll("#cc-eff-win .cc-win").forEach((b) =>
  b.addEventListener("click", () => {
    ccEffWindow = (b as HTMLElement).dataset.window!;
    document.querySelectorAll("#cc-eff-win .cc-win").forEach((x) => x.classList.toggle("active", x === b));
    refreshEfficiency();
  }),
);
document.querySelectorAll("#cc-skills-win .cc-win").forEach((b) =>
  b.addEventListener("click", () => {
    ccSkillsWindow = (b as HTMLElement).dataset.window!;
    document.querySelectorAll("#cc-skills-win .cc-win").forEach((x) => x.classList.toggle("active", x === b));
    refreshSkills();
  }),
);
document.querySelectorAll("#cc-sessions-win .cc-win[data-window]").forEach((b) =>
  b.addEventListener("click", () => {
    ccSessionsWindow = (b as HTMLElement).dataset.window!;
    document.querySelectorAll("#cc-sessions-win .cc-win[data-window]").forEach((x) => x.classList.toggle("active", x === b));
    refreshSessions();
  }),
);
document.getElementById("cc-sessions-star-filter")!.addEventListener("click", (e) => {
  ccSessionsStarOnly = !ccSessionsStarOnly;
  (e.currentTarget as HTMLElement).classList.toggle("active", ccSessionsStarOnly);
  refreshSessions();
});
document.getElementById("cc-sessions-redact")!.addEventListener("click", (e) => {
  ccSessionsRedact = !ccSessionsRedact;
  (e.currentTarget as HTMLElement).classList.toggle("active", ccSessionsRedact);
  ccSessionSelected = null;
  refreshSessions();
});
// 계정 라벨 가림 토글 — 상태 영속 + refreshControlCenter로 KPI·계정 섹션 재렌더(라벨→해시).
const acctRedactBtn = document.getElementById("btn-cc-acct-redact")!;
acctRedactBtn.classList.toggle("active", ccAcctRedact); // 복원 상태 반영
acctRedactBtn.addEventListener("click", (e) => {
  ccAcctRedact = !ccAcctRedact;
  localStorage.setItem("cys-cc-acct-redact", ccAcctRedact ? "1" : "0");
  (e.currentTarget as HTMLElement).classList.toggle("active", ccAcctRedact);
  refreshControlCenter();
  renderUsageBar(); // U1: 사이드바 사용량 패널 툴팁의 이메일도 같은 가림을 따른다
});
// ★0.14.43 계정 숨기기/보이기 — 행은 5초마다 innerHTML 로 다시 그려지므로 리스너는 호스트 하나에 위임한다. 숨김은 뷰어별(localStorage ·
// 사이드바와 같은 키). 단추 문구·흐림과 사이드바는 바로 다시 그리고, KPI·토큰 막대는 refreshControlCenter 가 다시 그린다(🔒 토글과 같은 경로).
const ccAcctHost = document.getElementById("cc-accounts");
if (ccAcctHost)
  ccAcctHost.addEventListener("click", (e) => {
    const btn = e.target instanceof Element ? e.target.closest(".cc-acct-hide") : null;
    const key = btn ? btn.getAttribute("data-acct-key") : null;
    if (!key) return;
    toggleUsageAcctHidden(key);
    renderAccounts();
    renderUsageBar();
    void refreshControlCenter();
  });
// 스킬 보드 검색 — 카탈로그 버튼 필터(재fetch 없이 renderBoardDomains 재렌더).
document.getElementById("cc-board-search")!.addEventListener("input", (e) => {
  ccBoardSearch = (e.currentTarget as HTMLInputElement).value;
  renderBoardDomains();
});
document.getElementById("btn-update")!.addEventListener("click", () => onUpdateButton());
document.getElementById("btn-agent-install")!.addEventListener("click", () => void agentInstallMenuFlow(invoke, listen));
document.getElementById("btn-restart-daemon")!.addEventListener("click", () => void manualRestartAllDaemons());
document.getElementById("btn-factory-reset")!.addEventListener("click", () => void factoryResetFlow());
document.getElementById("btn-theme")!.addEventListener("click", (e) =>
  openThemePopover(e.currentTarget as HTMLElement),
);
// 역할 분리(오너 2026-06-29 결정): "새 워크스페이스"(btn-ws-new) = 기본/현재 데몬의 일반 워크스페이스
// (addWorkspace) — 부서가 아니다. 격리 부서 데몬 생성은 전문가용 칸 "팀 직접 만들기"(btn-ws-dept→openTeamCreateFlow) 전담.
// 새 ws를 master로 선언 시 공유 데몬 claim 충돌은 데몬 레벨 claim_denied(cysd handlers.rs·kill 없음)가
// 비파괴 방어한다(생태계 죽지 않음·거부만). guard-master-claim(Fix2') 부트 자동발동 배선은 별건(헌법 토큰).
document.getElementById("btn-ws-new")!.addEventListener("click", () => {
  if (daemonActionBlocked()) return; // ★P1-3: 리셋 진행/완료 중 새 워크스페이스 차단(무반응 금지)
  void addWorkspace();
});

// (2026-08-20 P2) ▶CEO/▶부서장/셸설치 버튼 3종 제거 — 기동 경로는 pane 마스터 선언(role-bootstrap 훅 체인)·cys launch-agent·phoenix 복원으로 잔존.
// Rust 커맨드(start_master 등)는 존치(git log 참조). 버튼 복원은 HTML 2줄+핸들러 재추가로 가역.
// (2026-08-25) ★셸설치 버튼만 복원 — 제거 사유였던 결함 4종을 함께 고쳤다: ①플랫폼 게이팅 없음
// (macOS 양성 판정 시에만 hidden 해제) ②그림자화·검증실패를 "설치 완료"로 오보고(status 3분류 →
// 등급 분리) ③해제 경로 부재(같은 버튼이 상태 2종을 겸함 + confirmModal 확인) ④검증 무기한 대기.
// 배선은 #btn-cc-glance-face 리스너 직후, 판정은 clipath.ts(순수·clipath.test.ts). ▶CEO/▶부서장
// 두 버튼은 **복원 대상이 아니다** — 위 이원 경로가 정본이다.

// ★R8(WP-2): 시작 시 1회 CEO PENDING 고지 — cys-dept 알림이 가리키는 실존 컨트롤(팔레트
// "CEO 승격 진행")로 안내. 폴링 없음(시작 1회+팔레트 온디맨드 — WINAUDIT 타이머 증식 방지).
(async () => {
  try {
    if (await invoke("ceo_pending")) {
      toast("feed", "CEO 승격 대기 중", "부서가 존재합니다 — base 부트 완료 후 명령 팔레트의 'CEO 승격 진행'으로 승인할 수 있습니다.");
    }
  } catch {
    /* 데몬 미가동 등 — 침묵(다음 시작·팔레트에서 재확인) */
  }
})();

// ---------- 사이드바 폭 드래그 + 글자 배율 (오너 요청 2026-07-12) ----------
// 폭·배율은 CSS 변수(--wsbar-w/--wsbar-font)가 진실원, localStorage 영속. 클램프 산식=wsbar.ts.
// pane 재렌더는 이중 안전: 각 pane의 ResizeObserver(→fitPane)가 폭 변화에 자동 발화하고,
// 드래그 종료 시 refitAllPanes()로 전 pane 강제 재적합+xterm 재렌더를 한 번 더 보장한다.
let wsbarW = clampWsbarWidth(Number(localStorage.getItem("cys-wsbar-w")) || WSBAR_W_DEFAULT);
let wsbarFont = clampWsbarFont(Number(localStorage.getItem("cys-wsbar-font")) || 1);
function applyWsbarVars() {
  document.documentElement.style.setProperty("--wsbar-w", `${wsbarW}px`);
  document.documentElement.style.setProperty("--wsbar-font", String(wsbarFont));
}
applyWsbarVars(); // 마운트 시 저장값 복원

function refitAllPanes() {
  for (const rt of panes.values()) {
    fitPane(rt); // 숨김/미배치 pane은 fitPane 내부 가드가 거른다
    rt.term.refresh(0, rt.term.rows - 1); // PTY rows/cols 불변이어도 화면 재렌더 보장
  }
}

const wsbarDrag = document.getElementById("wsbar-drag");
wsbarDrag?.addEventListener("mousedown", (e0: MouseEvent) => {
  e0.preventDefault();
  const startX = e0.clientX, startW = wsbarW;
  document.body.classList.add("wsbar-resizing");
  const move = (e: MouseEvent) => {
    wsbarW = clampWsbarWidth(startW + (e.clientX - startX));
    applyWsbarVars(); // 드래그 중 실시간 반영 — pane ResizeObserver가 연속 refit(60ms 디바운스)
  };
  const up = () => {
    window.removeEventListener("mousemove", move, true);
    window.removeEventListener("mouseup", up, true);
    document.body.classList.remove("wsbar-resizing");
    localStorage.setItem("cys-wsbar-w", String(wsbarW));
    refitAllPanes();
  };
  window.addEventListener("mousemove", move, true);
  window.addEventListener("mouseup", up, true);
});
wsbarDrag?.addEventListener("dblclick", () => {
  wsbarW = WSBAR_W_DEFAULT;
  applyWsbarVars();
  localStorage.setItem("cys-wsbar-w", String(wsbarW));
  refitAllPanes();
});

function applyWsbarFontStep(dir: number) {
  wsbarFont = clampWsbarFont(wsbarFont + dir * WSBAR_FONT_STEP);
  applyWsbarVars();
  localStorage.setItem("cys-wsbar-font", String(wsbarFont));
  renderUsageBar(); // ★0.14.44 D1 — 글자 배율 1.6 이상이면 자동 방식이 한 줄형으로 바뀐다(본문 모델이 달라지면 다시 그린다)
}
document.getElementById("btn-ws-font-minus")?.addEventListener("click", () => applyWsbarFontStep(-1));
document.getElementById("btn-ws-font-plus")?.addEventListener("click", () => applyWsbarFontStep(+1));
// ---------- U17 「전문가용」 칸 · 팀 직접 만들기(만들기 전 확인 창 1회) ----------
// 오너 지시(2026-09-23): 팀(부서)을 직접 만드는 메뉴는 사이드바 바닥 「전문가용」 칸 안으로, 만들기 전 확인 창 1회.
// 종전 ＋부서는 머리줄 ＋(새 워크스페이스) 바로 옆이라 잘못 누르기 쉬웠고, 카탈로그가 없으면 클릭 1회에 곧바로
// 새 데몬·CEO 승격·티켓·편성 최대 5석까지 만들었다. 팔레트 act:dept 는 확인·가드 없이 `void addDeptWorkspace()` 로
// 실패까지 삼켰다(조사 F1). 이제 두 입구 모두 openTeamCreateFlow → confirmAndCreateTeam → launchDept 한 길이다.
// 판정·문구는 deptcreate.ts(순수 · deptcreate.test.ts), 배선 핀은 expertwiring.test.ts.
// ★index.html 의 #wsbar-expert 는 **빈 칸**이다 — A2·A3 가 공용 꼬리(#wsbar-foot) 마크업을 바이트 그대로 공유해
//   병합 충돌을 없애기 위해서다. 토글·본문·버튼은 여기서 만든다. id `btn-ws-dept` 는 유지(style.css :disabled 규칙).
// ★부서 생성은 사람(오너)이 누르는 경로다 — 에이전트가 부를 수 있는 새 단축로를 만들지 않는다(역할 분리 불변).

/** 흐름 결과 — U16(말로 팀 만들기) 카드가 created 일 때만 후속 처리(feed 해소)를 하도록 돌려준다. */
type TeamCreateOutcome = "created" | "cancelled" | "busy" | "blocked" | "failed" | "menu";
/** 입구에서 한 번 읽은 레지스트리·카탈로그 — 확인 창 문구와 exit 3 재확인이 같은 스냅샷을 본다. */
interface TeamCreateCtx {
  catalog: DeptCatalog | null;
  registry: DeptRegistry | null; // null = 조회 실패(확인 창이 단정하지 않는 문구를 쓴다)
  allRunning: boolean;
  catalogUnreadable: boolean;
}

let expertOpen = false; // 앱이 켜져 있는 동안만 기억(다시 켜면 접힘 — 설계 D2 · 저장소 미사용)
const deptBtnEl = (): HTMLButtonElement | null => document.getElementById("btn-ws-dept") as HTMLButtonElement | null;

function setExpertOpen(open: boolean): void {
  expertOpen = open;
  const body = document.getElementById("wsbar-expert-body");
  const toggle = document.getElementById("btn-expert-toggle");
  if (body) body.hidden = !open;
  if (toggle) {
    toggle.setAttribute("aria-expanded", open ? "true" : "false");
    const chev = toggle.querySelector(".expert-chev");
    if (chev) chev.textContent = open ? "▾" : "▸";
  }
}

/** #wsbar-expert 안에 토글 + 기본 접힘 본문(팀 직접 만들기)을 만든다. 멱등 · 널 안전(칸이 없으면 아무것도 안 한다).
 *  ★접힌 본문은 `hidden` 이다 — style.css 가 #wsbar-expert-body 에 display 를 주면 짝 규칙([hidden]{display:none})이
 *  함께 있어야 기본 접힘이 조용히 무너지지 않는다(반박 D4 · expertwiring.test.ts 핀). */
function mountExpertSection(): void {
  const host = document.getElementById("wsbar-expert");
  if (!host || document.getElementById("btn-ws-dept")) return;
  const toggle = document.createElement("button");
  toggle.type = "button";
  toggle.id = "btn-expert-toggle";
  toggle.setAttribute("aria-expanded", "false");
  toggle.setAttribute("aria-controls", "wsbar-expert-body");
  toggle.title = "전문가용 — 팀을 메뉴로 직접 만들기 등";
  const chev = document.createElement("span");
  chev.className = "expert-chev";
  chev.setAttribute("aria-hidden", "true");
  chev.textContent = "▸"; // 그룹 헤더와 같은 글리프(윈도우 폰트 추가 의존 없음 · 이모지 금지 관례)
  const label = document.createElement("span");
  label.className = "expert-label";
  label.textContent = "전문가용";
  toggle.append(chev, label);
  const body = document.createElement("div");
  body.id = "wsbar-expert-body";
  body.hidden = true;
  const dept = document.createElement("button");
  dept.type = "button";
  dept.id = "btn-ws-dept";
  dept.textContent = "팀 직접 만들기";
  dept.title = "팀(독립 부서장·전용 데몬) 직접 만들기 — 만들기 전에 확인 창이 한 번 뜹니다";
  body.appendChild(dept);
  host.replaceChildren(toggle, body);
  toggle.addEventListener("click", () => setExpertOpen(!expertOpen));
  dept.addEventListener("click", () => {
    openTeamCreateFlow({ anchor: dept }).catch((e) => toast("watchdog", "팀 만들기 실패", String(e)));
  });
}
try {
  mountExpertSection();
} catch {
  /* 칸을 못 만들어도 앱은 뜬다 — 명령 팔레트(⌘K) '팀 직접 만들기'가 같은 흐름을 연다 */
}
// U1: 사용량 패널 초기 렌더('사용량 확인 대기 중') — start() 와 무관하게 여기서 1회. 복원이 길거나 start() 가
// 실패해도(그 경로엔 10초 틱이 없다) 빈 섹션이 남지 않는다(반박 D4·D5). 스스로 오류를 삼킨다.
// 대기 문구는 무기한 남아도 참인 말이다('바로 보려면 Control Center > Live' — 그 경로도 force 조회라 된다 · 리뷰1 M8).
renderUsageBar();

// 진행 중 가드 — DOM 버튼(disabled)이 아니라 모듈 변수다(조사 F4: 버튼이 옮겨지거나 없으면 모든 생성이 조용한 no-op).
let deptLaunchInFlight = false;
// 부서 런칭 실행(공통) — placeholder 탭·in-flight 가드. catalogKey=undefined → 번호 팀(레거시 dept-N).
// ⑤(gemini R2): invoke 실패 reject 를 try/catch 로 받아 토스트 + 버튼 해제(버튼 freeze 방지).
// ①(gemini R2 ★BLOCKER): create exit code 별 분기 — exit5(account dir 미존재=계정누수)는 레거시 폴백 절대 금지.
// ★U17: exit3(카탈로그 부재)도 더는 번호 팀을 **자동으로** 만들지 않는다 — 대상이 바뀌었으므로 새 대상에 대한 확인 창을
//   한 번 더 띄운다(설계 D5 · 윈도우에서 HOME≠USERPROFILE 이면 GUI 와 cys-dept 가 다른 카탈로그를 보는 경로도 닫힌다).
async function launchDept(catalogKey: string | undefined, ctx: TeamCreateCtx, displayName?: string): Promise<TeamCreateOutcome> {
  if (daemonActionBlocked()) return "blocked"; // ★A4: 리셋 진행/완료 중 부서 데몬 spawn 차단 — 확인 창 대기 중 상태 변화 대비 재검사
  if (deptLaunchInFlight) {
    notifyTeamFlowBusy(); // 연타·중복 생성 차단 — 조용히 끝내지 않는다
    return "busy";
  }
  deptLaunchInFlight = true;
  const btn = deptBtnEl(); // 표시 전용(없어도 가드는 동작)
  const prevLabel = btn?.textContent || "팀 직접 만들기";
  if (btn) {
    btn.disabled = true;
    btn.textContent = "만드는 중…"; // 진행 표시 — launch await 동안(placeholder 탭은 즉시 보임)
  }
  let fallbackLegacy = false;
  let outcome: TeamCreateOutcome = "failed";
  // ★R1F-UB(S4 n1 의 동반): 새 시도가 시작되면 지난 실패 알림(지속 알림 — 수명 60초)을 걷는다 — 재시도가 성공했는데 '팀 만들기 실패' 가 남아 있지 않게(종전 8초 토스트는 저절로 사라졌다). 실패하면 같은 id 로 다시 난다.
  dismissToast("dept-create-failed");
  try {
    await addDeptWorkspace(catalogKey);
    outcome = "created";
  } catch (e) {
    // main.rs 가 create 실패를 'dept-create:<code>:<stderr>' 로 전달(레거시 allocate 실패는 평문).
    const msg = String(e);
    const m = /^dept-create:(-?\d+):/.exec(msg);
    const code = m ? parseInt(m[1], 10) : null;
    if (code === 5) {
      // ★보안: account dir 미존재 = 계정 격리 불가 → 비격리 레거시 dept-N 으로 우회 금지(계정누수 차단)·하드 에러.
      toast("watchdog", "부서 생성 차단(계정 격리 불가)", "account dir 미존재 — 레거시 폴백 금지(보안). 카탈로그 account 경로 점검.");
    } else if (code === 4) {
      // 카탈로그에 정의되지 않은 키 → 에러(레거시 폴백 안 함 — 의도치 않은 무명 부서 방지).
      toast("watchdog", "부서 생성 실패(카탈로그 키)", "카탈로그 미정의 부서 — 레거시 폴백 안 함.");
    } else if (code === 3 && catalogKey !== undefined) {
      fallbackLegacy = true; // 카탈로그 파일 부재(비격리 위험 없음·번호만) — 아래에서 새 대상 재확인
    } else {
      // ★R1F-UB(S4 n1): 이 실패 문구는 로그 경로와 환경변수 이름이 든 150자 넘는 글이다 — 8초 토스트로는 읽고 옮기기 어렵다. **지속 알림**(이 파일이 이미 쓰는 sticky · 닫기 버튼 있음 · 수명 60초 ·
      //   같은 id 는 갱신)으로 낸다. 문구(msg)는 받은 그대로다. 알람 이력에는 종전처럼 남는다.
      stickyToast("dept-create-failed", "watchdog", "팀 만들기 실패", msg);
    }
  } finally {
    deptLaunchInFlight = false; // 성공/실패 무관 항상 해제(버튼 freeze·영구 busy 방지)
    if (btn) {
      btn.disabled = false;
      btn.textContent = prevLabel;
    }
  }
  if (fallbackLegacy) {
    const plan = buildDeptCreatePlan({ key: undefined, catalog: null, registry: ctx.registry, fallbackFrom: displayName ?? catalogKey });
    if (!(await confirmModal(plan.title, plan.body, plan.yesLabel, plan.noLabel))) return "cancelled";
    return await launchDept(undefined, ctx, plan.displayName); // 번호 팀은 exit 3 을 내지 않는다(재귀 1단 상한)
  }
  return outcome;
}

// 팀 만들기 흐름 재진입 가드 — ★첫 await **앞**에서 세우고 finally 로 푼다(반박 D1 major).
// 목록 조회 await 중에 포커스가 남은 버튼으로 Enter/Space 가 다시 들어오면 확인 창이 겹쳐 뜨고, 둘 다 승인하면
// 팀이 2개 생긴다 — clipath.test.ts '재진입 차단이 첫 await 앞' 과 같은 계열이다.
let teamFlowBusy = false;

/** 팀 만들기가 이미 진행 중일 때의 안내 1줄(리뷰1 M4) — 생성이 도는 동안(대기 문구로는 보통 30초 안팎 · 윈도우 11 러너 실측 약 44초) 팔레트로 다시 누르면 버튼 라벨
 *  ('만드는 중…')이 안 보이는 곳이라 아무 반응이 없었다. 결과 "busy" 를 받는 호출측(U16 카드 등)은 따로 알릴 필요 없다. */
function notifyTeamFlowBusy(): void {
  toast(
    "watchdog",
    "팀 만들기 진행 중",
    deptLaunchInFlight ? "팀을 만드는 중입니다 — 끝난 뒤 다시 시도하세요" : "열려 있는 팀 만들기 창을 먼저 마치거나 닫아 주세요",
  );
}

/** 확인 창 1회 → 생성. U16(말로 팀 만들기) 카드도 이 함수를 재사용할 수 있다(키와 조회 스냅샷만 넘기면 된다).
 *  반환: created · cancelled(아무것도 안 만듦) · busy(다른 흐름 진행 중) · blocked(리셋·교대 중) · failed. */
async function confirmAndCreateTeam(key: string | undefined, ctx: TeamCreateCtx): Promise<TeamCreateOutcome> {
  if (teamFlowBusy) {
    notifyTeamFlowBusy();
    return "busy";
  }
  teamFlowBusy = true;
  try {
    if (daemonActionBlocked()) return "blocked";
    const plan = buildDeptCreatePlan({
      key,
      catalog: ctx.catalog,
      registry: ctx.registry,
      allRunning: ctx.allRunning,
      catalogUnreadable: ctx.catalogUnreadable,
    });
    // 기본 포커스는 [취소](confirmModal) — 무심코 친 Enter 가 생성을 승인하지 않는다.
    if (!(await confirmModal(plan.title, plan.body, plan.yesLabel, plan.noLabel))) return "cancelled";
    return await launchDept(key, ctx, plan.displayName);
  } finally {
    teamFlowBusy = false;
  }
}

/** 입구(전문가용 버튼·명령 팔레트) — 레지스트리·카탈로그를 읽어 고를 팀이 있으면 메뉴, 번호 팀만 남으면 곧바로 확인 창.
 *  메뉴를 띄우면 "menu" 를 돌려주고, 고른 뒤의 확인·생성은 confirmAndCreateTeam 이 같은 가드로 잇는다. */
async function openTeamCreateFlow(opts: { anchor?: HTMLElement | null } = {}): Promise<TeamCreateOutcome> {
  if (teamFlowBusy) {
    notifyTeamFlowBusy();
    return "busy";
  }
  teamFlowBusy = true;
  let direct: TeamCreateCtx | null = null;
  try {
    if (!started) {
      // ★시나리오3: 복원 진행 중 발급 금지(레지스트리 미확정 윈도우 회피) — 조용히 무시하지 않고 안내한다(조사 F6).
      toast("watchdog", "복원 중입니다", "화면 복원이 끝난 뒤 다시 눌러 주세요.");
      return "blocked";
    }
    if (daemonActionBlocked()) return "blocked";
    // 현재 열린 부서 탭의 mission_key 집계 → '미사용 팀'만 제시. 레지스트리 socket↔mission_key 대조(데몬 호출 없음·경량).
    const openSockets = new Set(workspaces.map((w) => w.socket).filter((s): s is string => !!s));
    const runningKeys = new Set<string>();
    let registry: DeptRegistry | null = null;
    try {
      // 둘 다 로컬 파일 판독이지만 상한을 둔다 — 넘기면 이 가드가 영구히 잡혀 팀 만들기가 죽기 때문이다(T_REG: 넘기면 미조회로 진행).
      registry = (await rpcT(invoke("list_depts"), T_REG)) as DeptRegistry;
      for (const e of Object.values(registry?.depts ?? {})) {
        if (e?.mission_key && e.socket && openSockets.has(e.socket)) runningKeys.add(e.mission_key);
      }
    } catch {
      registry = null; // 레지스트리 미조회 — 필터 없이 전체 제시 · 확인 창은 단정하지 않는 문구
    }
    let catalog: DeptCatalog | null = null;
    let catalogUnreadable = false;
    try {
      catalog = (await rpcT(invoke("read_dept_catalog"), T_REG)) as DeptCatalog;
    } catch (e) {
      // ★C2(2026-09-17 3라운드): read_dept_catalog 는 **부재만** 빈 값이고 판독 실패(cp949·손상 JSON)는 Err 다.
      //   카탈로그가 있는데 못 읽은 것이므로 사유를 말한다. 동작은 종전과 같다(번호 팀으로 진행 · 크래시·드롭 없음).
      catalog = null;
      catalogUnreadable = true;
      toast("watchdog", "부서 카탈로그를 읽지 못했습니다", `번호 팀으로 진행합니다. 사유: ${String(e).slice(0, 300)}`);
    }
    const ctx: TeamCreateCtx = { catalog, registry, allRunning: false, catalogUnreadable };
    const items: { label: string; action: () => void }[] = [];
    for (const [key, d] of Object.entries(catalog?.departments ?? {})) {
      if (d?.mission_key && runningKeys.has(d.mission_key)) continue; // 미사용 팀만
      items.push({ label: d?.display || key, action: () => void confirmAndCreateTeam(key, ctx).catch((e) => toast("watchdog", "팀 만들기 실패", String(e))) });
    }
    if (items.length) {
      const legacy = predictLegacyDeptName(registry) ?? "dept-N";
      items.push({ label: `번호로 새 팀 만들기(${legacy})`, action: () => void confirmAndCreateTeam(undefined, ctx).catch((e) => toast("watchdog", "팀 만들기 실패", String(e))) });
      // 팔레트로 들어왔는데 전문가용 칸이 접혀 있으면 버튼 rect 가 0 이다 → (0,0)·상단바 위가 아니라 창 가운데에(반박 D3).
      const r = (opts.anchor ?? deptBtnEl())?.getBoundingClientRect();
      if (r && r.width > 0 && r.height > 0) showCtxMenu(r.left, r.bottom, items);
      else showCtxMenu(Math.max(4, Math.round(window.innerWidth / 2 - 120)), Math.max(4, Math.round(window.innerHeight / 3)), items);
      return "menu";
    }
    // 고를 카탈로그 팀이 없다(카탈로그 부재·손상 OR 전부 열림) → 메뉴 없이 번호 팀 확인 창으로 곧장(종전 '클릭 1회 = 즉시 생성' 폐지).
    ctx.allRunning = Object.keys(catalog?.departments ?? {}).length > 0;
    direct = ctx;
  } finally {
    teamFlowBusy = false;
  }
  // 가드를 푼 **직후 동기적으로** 확인 창 함수가 다시 잡는다(사이에 await 0 → 재진입 창 없음).
  return direct ? await confirmAndCreateTeam(undefined, direct) : "failed";
}

window.addEventListener("keydown", (e) => {
  if (e.isComposing || e.keyCode === 229) return; // IME 조합 중 무시
  if (paletteOpen) return; // 07: 팔레트 열림 중 전역 단축키 누수 차단(검색 타이핑이 ⌘W/T/D/G 발화 방지 · 적대검증 교정)
  // ★P1-3: 확인 모달이 떠 있으면 전역 단축키가 **뒤의 세션을 건드리지 못하게** 막는다.
  // 시뮬레이션 지적: 파괴적 다이얼로그를 닫으려던 사용자의 ⌘W 가 확인 없이 뒤 pane 을 죽였다.
  if (document.querySelector(".modal-overlay")) return;
  // ★S1 수정3: 이름을 고치는 중에도 같다 — 이름 칸에 커서를 둔 채 누른 ⌘W 가 뒤의 pane 세션을 닫지 못하게 한다
  //   (종전에는 편집이 금방 닫혀 드러나지 않았다; 이제 주인이 끝낼 때까지 열려 있다).
  if (inlineRenameOpen(document)) return;
  const mod = e.metaKey || e.ctrlKey;
  if (!mod) return;
  if (e.key === "k") {
    // 07: ⌘K — Command Palette 기동(미사용 키, 충돌 없음)
    e.preventDefault();
    openPalette();
    return;
  }
  if (e.key === "t") {
    e.preventDefault();
    actionNew();
  } else if (e.key === "d" && !e.shiftKey) {
    e.preventDefault();
    actionSplit("row");
  } else if ((e.key === "D" || e.key === "d") && e.shiftKey) {
    e.preventDefault();
    actionSplit("col");
  } else if (e.key === "w") {
    e.preventDefault();
    actionClose();
  } else if (e.key === "=" || e.key === "+") {
    e.preventDefault();
    ccOpen ? applyPanelZoom(+1) : applyZoom(+1);
  } else if (e.key === "-") {
    e.preventDefault();
    ccOpen ? applyPanelZoom(-1) : applyZoom(-1);
  } else if (e.key === "0") {
    e.preventDefault();
    ccOpen ? applyPanelZoom(null) : applyZoom(null);
  } else if (e.key === "g" && ccOpen) {
    // HUD-5: ⌘G로 Glance↔Ops 전환(CC 열린 동안만 — 일반 ⌘G와 충돌 회피)
    e.preventDefault();
    applyCcDensity(ccDensity === "glance" ? "ops" : "glance");
  }
});

start()
  .catch((e) => {
    document.getElementById("daemon-info")!.textContent = `startup failed: ${e}`;
    // ★복원이 예외로 죽어도 **화면은 떠야 하고 자가치유는 켜져야 한다**(2026-09-16 성찰 1회).
    // 종전에는 여기서 죽으면 start() 말미의 render() 와 `started = true` 에 도달하지 못해
    //   ① 탭이 하나도 그려지지 않고(백지)
    //   ② 3초 틱이 `if (!started) return;` 으로 즉시 빠져 **자가치유마저 영구히 꺼진** 채 남았다.
    // 손상된 저장본(예: 트리에 비정상 노드) 하나면 앱이 그 상태로 브릭된다 — 그 경로를 막는다.
    // 부분 상태라도 그리고, 틱을 켜서 노드가 스스로 붙게 한다(사용자 조치 0회).
    try {
      if (workspaces.length === 0) {
        workspaces = [{ id: wsCounter++, name: UNTITLED, tree: null }];
        activeWs = 0;
      }
      // ★`started = true` 가 **먼저**다(2026-09-16 성찰 2회). render() 뒤에 두면, 이 복구가
      // 정확히 겨냥한 입력(손상된 트리)에서 render() 가 또 던져 자가치유까지 꺼진 채 브릭된다.
      // 자가치유는 그리기 성공에 의존해서는 안 된다.
      started = true;
      try {
        render();
      } catch {
        // 마지막 그물: 손상된 트리를 버리고 빈 탭이라도 세운다(백지보다 빈 탭이 낫다).
        // ★버리기 전에 원본을 옆 키로 1회 복사한다 — 이 경로는 곧바로 saveLayout 으로 이어져
        // 사용자의 모든 탭·그룹·분할을 단일 키에 덮는다. '빈 탭이 백지보다 낫다'와 '사용자
        // 배치는 비가역'을 둘 다 지키는 길은 백업뿐이다(복구: 이 키를 LAYOUT_KEY 로 되돌린다).
        try {
          const prev = localStorage.getItem(LAYOUT_KEY);
          if (prev) localStorage.setItem(`${LAYOUT_KEY}.bak`, prev);
        } catch {
          /* 저장소 자체가 막혔다면 백업도 불가 — 그래도 화면은 세운다 */
        }
        workspaces = [{ id: wsCounter++, name: UNTITLED, tree: null }];
        activeWs = 0;
        render();
      }
      refreshPaneTitles();
      toast(
        "health",
        "복원 중 문제가 있었습니다",
        "화면은 계속 쓰실 수 있습니다. 살아 있는 노드는 몇 초 안에 자동으로 다시 붙습니다.",
      );
    } catch (e2) {
      document.getElementById("daemon-info")!.textContent = `startup failed: ${e} / recovery failed: ${e2}`;
    }
  })
  .finally(() => {
    startRestoringSince = null; // ★W-2 결정 A: 복원 구간은 start() 가 끝나면(정상·예외·중단) 반드시 닫힌다
  });

// 0153-B (0.15.3): ask the backend to start Claude once after the agent-CLI install. Every decision lives in Rust
// (src/autostart_run.rs); this only retries a few times while the first plain terminal is still printing or not idle yet.
// Errors are logged, never shown as a dialog and never block the app.
let claudeAutostartBusy = false;
// B12d: a request (e.g. 'agent-install-done') that arrives while a check is in flight is kept, not dropped: the
// in-flight check may already have read the install as still running. Any number of such requests collapse into ONE
// fresh check after the current one ends (also after an error). Rust still decides; its typed marker stops a second start.
let claudeAutostartRetained = false;
async function claudeAutostartSoon(): Promise<void> {
  if (claudeAutostartBusy) {
    claudeAutostartRetained = true;
    return;
  }
  claudeAutostartBusy = true;
  try {
    for (let attempt = 0; attempt < 6; attempt++) {
      await new Promise((r) => setTimeout(r, 3000));
      const res = (await invoke("claude_autostart")) as {
        typed?: boolean;
        waiting_for_terminal?: boolean;
        lines?: string[];
        notice?: string | null;
        path_notice?: string | null;
      };
      for (const l of res?.lines ?? []) console.info("[claude-autostart]", l);
      // FIX1 bar 2: Claude was not started (the terminal was not free) - one plain notice, never typed.
      if (res?.notice) stickyToast("claude-autostart", "watchdog", "Claude", res.notice);
      // When the app PATH misses a selected CLI folder, show the recorded paths as text.
      if (res?.path_notice) {
        stickyToast("claude-path", "system", "PATH", res.path_notice);
        const d = stickyToasts.get("claude-path")?.el.querySelector(".toast-detail") as HTMLElement | null;
        if (d) d.style.whiteSpace = "pre-wrap";
      }
      if (!res?.waiting_for_terminal) return;
    }
  } catch (e) {
    console.warn("[claude-autostart]", e);
  } finally {
    claudeAutostartBusy = false;
    if (claudeAutostartRetained) {
      claudeAutostartRetained = false;
      void claudeAutostartSoon();
    }
  }
}
