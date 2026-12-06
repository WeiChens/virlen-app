// 通知器：发哪条、收哪条、点击能找回哪个会话、权限问几次。
//
// 出口是替身（真机上是系统通知，无头里恒为 unavailable，见 notifier.ts 文件头）。

import { expect, test } from 'nsh/test'
import { copy } from '../../domain/copy'
import { HostNotifier, type NotificationSink } from './notifier'

interface Sent {
  id: string
  title: string
  body: string
}

function fakeSink(): {
  sink: NotificationSink
  sent: Sent[]
  closed: string[]
  ensures: () => number
  press: (id: string) => void
} {
  const sent: Sent[] = []
  const closed: string[] = []
  let ensures = 0
  let listener: ((id: string) => void) | null = null
  return {
    sink: {
      ensure: async () => {
        ensures += 1
      },
      show: async (options) => {
        sent.push(options)
        return true
      },
      close: async (id) => {
        closed.push(id)
      },
      onPress: (next) => {
        listener = next
        return () => {
          listener = null
        }
      },
    },
    sent,
    closed,
    ensures: () => ensures,
    press: (id) => listener?.(id),
  }
}

test('完成提醒：标题空用品牌名、正文空用文案兜底、权限只问一次', async () => {
  const fake = fakeSink()
  const notifier = new HostNotifier(fake.sink)

  await notifier.completed({ sessionId: 's1', title: '', preview: '', failed: false })
  expect(fake.sent).toEqual([{ id: 'run:s1', title: copy.appName, body: copy.hostNotifyDone }])
  expect(fake.ensures()).toBe(1)

  // 出错：同一会话替换同一条（同 id），正文换成出错文案
  await notifier.completed({ sessionId: 's1', title: '会话一', preview: '', failed: true })
  expect(fake.sent[1]).toEqual({ id: 'run:s1', title: '会话一', body: copy.hostNotifyFailed })
  // 权限只问一次（反复弹通知不等于反复申请权限）
  expect(fake.ensures()).toBe(1)
})

test('审批提醒：一条一 id、点击能找回会话、收掉之后就不认了', async () => {
  const fake = fakeSink()
  const notifier = new HostNotifier(fake.sink)
  let opened: string | null = null
  notifier.onPress((sessionId) => {
    opened = sessionId
  })

  await notifier.approval({ requestId: 'r1', sessionId: 's2', title: '会话二', kind: 'tool' })
  await notifier.approval({ requestId: 'r2', sessionId: 's3', title: '', kind: 'user_choice' })
  expect(fake.sent.map((item) => item.id)).toEqual(['ask:r1', 'ask:r2'])
  expect(fake.sent[0].body).toBe(copy.hostNotifyApproval('tool'))
  // 没有会话标题时用品牌名，不是空标题
  expect(fake.sent[1].title).toBe(copy.appName)

  fake.press('ask:r1')
  expect(opened).toBe('s2')

  // 收掉一条：系统里那条消失，之后点它也不认了（切过去也没有卡可看）
  await notifier.closeApproval('r1')
  expect(fake.closed).toEqual(['ask:r1'])
  opened = null
  fake.press('ask:r1')
  expect(opened).toBe(null)

  // 完成提醒的会话 id 从 id 里直接解，不需要对照表
  fake.press('run:s1')
  expect(opened).toBe('s1')

  // 认不出来的 id 什么都不做
  opened = null
  fake.press('probe')
  expect(opened).toBe(null)
})
