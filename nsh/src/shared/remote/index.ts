// // @virlen-remote 0.8.0 —— vendored 快照，勿手改。
// 同步：node scripts/sync-remote.mjs（唯一源 = npm 包 virlen-remote）
// 手写的 barrel（不是从上游 index.ts 拷的）：上游会把 rtc / signaling / broadcast /
// link-kind 一并导出，那些在本端要么由 Rust 实现、要么没有环境支持。
// 只导出「本端真的用得上」的部分；要用新的协议函数时在这里加一行。

export { PROTOCOL_VERSION, HEADER_SIZE, DEFAULT_MAX_FRAME_PAYLOAD, FrameKind } from './protocol/frame'
export { encodeHeader, decodeHeader, frameBody, encodeFrames, Reassembler } from './protocol/frame'
export type { FrameHeader, DecodedMessage } from './protocol/frame'

export { BridgeError, toBridgeError } from './protocol/errors'
export type { ErrorCode, WireError, BridgeErrorOptions } from './protocol/errors'

export { newRequestId } from './protocol/ids'

export {
  GRANT_TTL_MS,
  randomKey,
  newDeviceKey,
  isDeviceKey,
  roomFor,
  hostKeyFromRoom,
  issueGrant,
  isGrantExpired,
  renewGrant,
  checkGrant,
  describeGrantRemaining,
} from './protocol/identity'
export type { DeviceKind, GrantRecord, CredentialRejectReason, RoomStatus } from './protocol/identity'

export {
  PAIRING_PAYLOAD_VERSION,
  PAIRING_TICKET_TTL_MS,
  buildPairingPayload,
  encodePairingPayload,
  buildPairingUrl,
  parsePairingPayload,
  roomOfPayload,
} from './protocol/pairing'
export type { PairingPayload } from './protocol/pairing'

export { normalizeChoiceAnswer, answerActionError, CHOICE_JOINER } from './protocol/answer'
export type { ChoiceAnswer } from './protocol/answer'

export { negotiate, intersectCapabilities } from './protocol/hello'
export type { HelloParams, HelloResult, ClientInfo } from './protocol/hello'

export { MESSAGE_QUOTE_CAPABILITY, MESSAGE_DELETE_CAPABILITY } from './protocol/message-actions'
export type { MessageQuote } from './protocol/message-actions'

// 两阶段消息加载的能力名（M2 起要向电脑端声明，M4 才用到它的行为）
export { MESSAGES_DETAIL_CAPABILITY } from './protocol/api'

export { MESSAGE_FILE_CAPABILITY, MESSAGE_FILE_MAX, sanitizeFileRefs } from './protocol/message-files'
export type { MessageFileRef } from './protocol/message-files'

export { SESSION_AGENT_CAPABILITY } from './protocol/agents'

export { COMPRESS_MODES, DEFAULT_COMPRESS_MODE, COMPRESS_MODE_CAPABILITY } from './protocol/compress'
export type { CompressMode } from './protocol/compress'

export { summarizeToolArgs, formatToolArgs, elideMiddle } from './protocol/tool-args'

export { Endpoint } from './protocol/endpoint'
export type { CallContext, EventContext, CallOptions, EndpointOptions } from './protocol/endpoint'

export { createCaller, createSubscriber, registerHandlers } from './protocol/api'
export type {
  ParamsOf,
  ResultOf,
  TypedCaller,
  TypedSubscriber,
  HandlerImpl,
  HostApi,
  HostEvents,
  MobileApi,
  MobileEvents,
  SessionSummaryDTO,
  MessageDTO,
  RuntimeDTO,
  RunningToolDTO,
  InteractionDTO,
  InteractionOutcome,
  AnswerRejectReason,
  SendParams,
  MsgPageParams,
  AnswerParams,
  AnswerAction,
  AnswerResult,
  FileEntryDTO,
} from './protocol/api'

export type { Transport, TransportState } from './transport/types'
export { MemoryTransport, createMemoryPair } from './transport/memory'
export type { MemoryTransportMetrics } from './transport/memory'
// transfer-tier 没搬（依赖 link-kind 的 LinkKind，而 link-kind 要 getStats 的 RTC 类型）：
// 链路档位是二期，届时在这里补 MESSAGE_DETAIL_CAPABILITY / transferTierOf。
