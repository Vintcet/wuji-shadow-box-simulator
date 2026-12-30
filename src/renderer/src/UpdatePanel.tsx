import { useCallback, useEffect, useRef, useState } from 'react'
import { Download, RefreshCw } from 'lucide-react'
import { isTauri } from '@tauri-apps/api/core'
import type { AppUpdate, UpdateProgress } from '../../shared/types'
import { wujiApi } from './api'

const AUTO_CHECK_KEY = 'wuji-auto-update'

function readAutoCheck(): boolean {
  try {
    return localStorage.getItem(AUTO_CHECK_KEY) !== 'off'
  } catch {
    return false
  }
}

export default function UpdatePanel({ busy }: { busy: boolean }) {
  const dialog = useRef<HTMLDialogElement>(null)
  const timer = useRef<number | undefined>(undefined)
  const started = useRef(false)
  const showAfterCheck = useRef(false)
  const [automatic, setAutomatic] = useState(readAutoCheck)
  const [checking, setChecking] = useState(false)
  const [update, setUpdate] = useState<AppUpdate | null>(null)
  const [status, setStatus] = useState('')
  const [progress, setProgress] = useState<UpdateProgress | null>(null)
  const [error, setError] = useState('')

  const check = useCallback(async (manual: boolean) => {
    window.clearTimeout(timer.current)
    started.current = true
    setChecking(true)
    setStatus('')
    try {
      const available = await wujiApi.checkUpdate()
      showAfterCheck.current = manual
      setUpdate(available)
      setError('')
      if (manual && !available) setStatus('已是最新版本')
    } catch (reason) {
      if (manual) setStatus(String(reason))
    } finally {
      setChecking(false)
    }
  }, [])

  useEffect(() => {
    if (started.current || !automatic || !isTauri()) return
    timer.current = window.setTimeout(() => void check(false), 1200)
    return () => window.clearTimeout(timer.current)
  }, [automatic, check])

  useEffect(() => {
    if (update && showAfterCheck.current) dialog.current?.showModal()
  }, [update])

  async function install() {
    if (!update || progress || busy) return
    setError('')
    setProgress({ route: '准备下载', percent: 0 })
    try {
      await wujiApi.installUpdate(update.version, setProgress)
    } catch (reason) {
      setError(String(reason))
      setProgress(null)
    }
  }

  return (
    <>
      <div className="update-controls">
        <label>
          <input
            type="checkbox"
            checked={automatic}
            onChange={(event) => {
              try {
                localStorage.setItem(AUTO_CHECK_KEY, event.target.checked ? 'on' : 'off')
              } catch {
                setStatus('无法保存设置，本次启动有效。')
              }
              setAutomatic(event.target.checked)
            }}
          />
          启动时检查
        </label>
        {update ? (
          <button className="icon-button update-available" type="button" onClick={() => dialog.current?.showModal()}>
            <Download size={14} />
            更新至 v{update.version}
          </button>
        ) : (
          <button className="icon-button" type="button" disabled={checking} onClick={() => void check(true)}>
            <RefreshCw size={13} className={checking ? 'spin' : ''} />
            {checking ? '检查中' : '检查更新'}
          </button>
        )}
      </div>
      {status && <p className="update-status" role="status">{status}</p>}
      <dialog
        ref={dialog}
        className="update-dialog"
        aria-labelledby="update-title"
        onCancel={(event) => { if (progress) event.preventDefault() }}
      >
        {update && (
          <>
            <h2 id="update-title">发现新版本 v{update.version}</h2>
            <p className="update-kind">Windows x64 · {update.installed ? '安装版' : '绿色版'} · {(update.size / 1048576).toFixed(1)} MB</p>
            {update.notes && <p className="update-notes">{update.notes}</p>}
            <p>{update.installed ? '安装完成后将自动重启。' : '将备份当前程序，在原位置更新并重启。'}价格缓存和开图历史会保留。</p>
            {busy && <p role="status">请等待价格更新或开图结束。</p>}
            {progress && (
              <section aria-live="polite">
                {progress.route} · {progress.percent === 100 ? '正在校验更新包' : `${progress.percent}%`}
                <progress max={100} value={progress.percent} aria-label="更新下载进度" />
              </section>
            )}
            {error && <p className="update-error" role="alert">{error}</p>}
            <footer>
              {progress ? (
                <button className="secondary-button" type="button" disabled={progress.percent === 100 || progress.route === '准备下载'}
                  onClick={() => void wujiApi.cancelUpdate().catch((reason) => setError(String(reason)))}>取消下载</button>
              ) : (
                <button className="secondary-button" type="button" onClick={() => dialog.current?.close()}>稍后</button>
              )}
              <button className="primary-button" type="button" disabled={!!progress || busy} onClick={install}>
                <Download size={16} />
                {progress ? '更新中' : error ? '重试更新' : '更新并重启'}
              </button>
            </footer>
          </>
        )}
      </dialog>
    </>
  )
}
