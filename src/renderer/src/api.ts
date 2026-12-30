import { Channel, invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type {
  AppData,
  AppUpdate,
  BoxPreviewRequest,
  BoxPreviewResult,
  BoxPriceItem,
  PriceRefreshProgress,
  PriceRefreshRequest,
  PriceRefreshResult,
  SimulationRequest,
  SimulationResult,
  UpdateProgress
} from '../../shared/types'

export const wujiApi = {
  checkUpdate: (): Promise<AppUpdate | null> => invoke('check_update'),
  cancelUpdate: (): Promise<void> => invoke('cancel_update'),
  installUpdate: (version: string, onProgress: (progress: UpdateProgress) => void): Promise<void> => {
    const progress = new Channel<UpdateProgress>()
    progress.onmessage = onProgress
    return invoke('install_update', { version, progress })
  },
  getData: (): Promise<AppData> => invoke('get_data'),
  getBoxPreview: (request: BoxPreviewRequest): Promise<BoxPreviewResult> => invoke('get_box_preview', { request }),
  getBoxPrices: (server: string): Promise<BoxPriceItem[]> => invoke('get_box_prices', { request: { server } }),
  refreshPrices: (request: PriceRefreshRequest): Promise<PriceRefreshResult> => invoke('refresh_prices', { request }),
  simulate: (request: SimulationRequest): Promise<SimulationResult> => invoke('simulate', { request }),
  onPriceRefreshProgress: (callback: (progress: PriceRefreshProgress) => void): (() => void) => {
    let unlisten: UnlistenFn | null = null
    let disposed = false

    listen<PriceRefreshProgress>('app:refresh-prices-progress', (event) => {
      callback(event.payload)
    }).then((nextUnlisten) => {
      if (disposed) {
        nextUnlisten()
      } else {
        unlisten = nextUnlisten
      }
    })

    return () => {
      disposed = true
      unlisten?.()
    }
  }
}
