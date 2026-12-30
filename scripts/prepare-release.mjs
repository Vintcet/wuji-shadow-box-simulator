// Prepare a GitHub release locally. Never upload the signing key or trust a key supplied by a mirror.
import { createHash, createPrivateKey, createPublicKey, sign, verify } from 'node:crypto'
import { copyFile, mkdir, readFile, writeFile } from 'node:fs/promises'
import { homedir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../', import.meta.url))
const tauri = join(root, 'src-tauri')
const build = join(tauri, 'target', 'release')
const { name, version } = JSON.parse(await readFile(join(root, 'package.json'), 'utf8'))
const config = JSON.parse(await readFile(join(tauri, 'tauri.conf.json'), 'utf8'))
const cargo = await readFile(join(tauri, 'Cargo.toml'), 'utf8')
if (!/^\d+\.\d+\.\d+$/.test(version) || version !== config.version || version !== cargo.match(/^version\s*=\s*"([^"]+)"/m)?.[1]) {
  throw new Error('请检查 package.json、tauri.conf.json 和 Cargo.toml 中的正式版本号是否一致。')
}

const keyPath = process.env.WUJI_SIGNING_KEY_PATH || join(homedir(), '.tauri', name, 'updater-private.pem')
const privateKey = createPrivateKey(await readFile(keyPath))
const publicKey = createPublicKey(privateKey)
const pinned = (await readFile(join(tauri, 'updater.pub'), 'utf8')).trim()
if (publicKey.asymmetricKeyType !== 'ed25519' || Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url').toString('hex') !== pinned) {
  throw new Error('签名密钥与应用内置公钥不匹配，停止打包。')
}

const output = join(build, 'github', `v${version}`)
await mkdir(output, { recursive: true })
async function artifact(kind, source) {
  const destination = join(output, `${name}-${version}-x64-${kind}.exe`)
  await copyFile(source, destination)
  const bytes = await readFile(destination)
  if (bytes.toString('ascii', 0, 2) !== 'MZ' || bytes.length > 64 * 1024 * 1024) {
    throw new Error(`无效的 Windows 构建产物 ${destination}`)
  }
  return { size: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex') }
}

const notes = (await readFile(join(root, 'release-notes.txt'), 'utf8')).trim()
const payload = JSON.stringify({
  version,
  notes,
  setup: await artifact('setup', join(build, 'bundle', 'nsis', `${config.productName}_${version}_x64-setup.exe`)),
  portable: await artifact('portable', join(build, `${name}.exe`))
})
const signature = sign(null, Buffer.from(payload), privateKey)
const manifest = JSON.stringify({ payload, signature: signature.toString('hex') }, null, 2) + '\n'
if (Buffer.byteLength(manifest) > 16384 || !verify(null, Buffer.from(payload), publicKey, signature)) {
  throw new Error('更新清单过大或签名自检失败。')
}
await writeFile(join(output, 'wuji-update.json'), manifest, 'utf8')
console.log(`已生成 v${version} 的安装版、绿色版和签名清单\n${output}`)
