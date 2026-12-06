// Transport 适配层的形状与生命周期（不连真链路：那需要信令服务 + 桌面端在线，
// 属于手验，见 docs/nsh-client/01 §7）。
import { expect, test } from 'nsh/test'
import { NshRtcTransport } from '../src/shared/transport/rtc'

test('构造后是 connecting，close() 后变 closed 且幂等', async () => {
  const transport = new NshRtcTransport({
    // `.invalid` 是保留域名：即使意外发起请求也不会打到真实服务
    baseUrl: 'https://example.invalid/api/rtc',
    room: 'virlen:test-host-key',
  })

  expect(transport.state).toBe('connecting')
  expect(transport.bufferedAmount).toBe(0)

  const states: string[] = []
  transport.onStateChange((state) => states.push(state))

  transport.close()
  // Rust 侧的回调经 `Callback::post` 在下一轮 JS turn 到达
  await new Promise<void>((resolve) => setTimeout(resolve, 30))

  expect(transport.state).toBe('closed')
  expect(states).toContain('closed')

  // 幂等：再关一次不报错、不再重复通知
  const before = states.length
  transport.close()
  await new Promise<void>((resolve) => setTimeout(resolve, 30))
  expect(states.length).toBe(before)
})

test('订阅与取消订阅成对', () => {
  const transport = new NshRtcTransport({
    baseUrl: 'https://example.invalid/api/rtc',
    room: 'virlen:test-host-key',
  })
  const off = transport.onMessage(() => {})
  expect(typeof off).toBe('function')
  off()
  off() // 重复取消不抛
  transport.close()
})
