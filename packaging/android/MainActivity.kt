package __PACKAGE__

import android.Manifest
import android.content.ContentValues
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.MediaStore
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.PowerManager
import android.provider.Settings
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

/**
 * 只做这几件原生的事：
 *  1. 把应用私有目录告诉 Dart（核心的证书、规则、备注都放这里）；
 *  2. 首次启动时一次性申请运行时权限（通知 / 存储）；
 *  3. 「管理所有文件」这类特殊权限没法直接弹框，只能跳系统页面，
 *     所以单独提供状态查询与跳转；
 *  4. 提供跳系统设置的入口。
 * 抓包核心本体是 libmolan_core.so，Dart 用 FFI 直接拉起，不经过这里。
 */
class MainActivity : FlutterActivity() {
    private val channelName = "molan/native"
    private val prefsName = "molan_native"
    private val requestCode = 0x4D4C
    private var pendingResult: MethodChannel.Result? = null

    // 系统文件选择器是异步的，结果要等 onActivityResult 回来再交给 Dart
    private val reqOpenDoc = 0x4D4D
    private val reqSaveDoc = 0x4D4E
    private var pendingOpen: MethodChannel.Result? = null
    private var pendingSave: MethodChannel.Result? = null
    private var pendingSaveName: String = "molan.json"
    private var pendingSaveBytes: ByteArray? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // 核心是自带 so 的独立二进制，先把它的目录建好，避免首帧 IO 抖动
        filesDir.mkdirs()
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, channelName)
            .setMethodCallHandler { call, result ->
                when (call.method) {
                    "paths" -> result.success(
                        mapOf(
                            "files" to filesDir.absolutePath,
                            "cache" to cacheDir.absolutePath,
                            "package" to packageName,
                            "sdk" to Build.VERSION.SDK_INT,
                            "model" to "${Build.MANUFACTURER} ${Build.MODEL}",
                        )
                    )
                    "permissionState" -> result.success(permissionState())
                    "ensurePermissions" -> {
                        val force = call.argument<Boolean>("force") ?: false
                        val asked = getSharedPreferences(prefsName, MODE_PRIVATE)
                            .getBoolean("perm_asked", false)
                        if (asked && !force) {
                            result.success(permissionState())
                        } else {
                            requestAll(result)
                        }
                    }
                    "requestAllFiles" -> {
                        // Android 11+ 的「所有文件访问权限」只能由系统页面授予
                        if (Build.VERSION.SDK_INT >= 30) {
                            try {
                                startActivity(
                                    Intent(
                                        Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                                        Uri.parse("package:$packageName")
                                    )
                                )
                            } catch (e: Exception) {
                                // 有些 ROM 没有这个页面，退回应用详情
                                startActivity(
                                    Intent(
                                        Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                                        Uri.parse("package:$packageName")
                                    )
                                )
                            }
                        }
                        result.success(permissionState())
                    }
                    "requestIgnoreBattery" -> {
                        // 抓包前台服务要活到用户手动停，进白名单是唯一稳的办法。
                        // 有些 ROM 会直接不放行，所以要 catch 住并回 false。
                        var ok = false
                        if (Build.VERSION.SDK_INT >= 23) {
                            try {
                                startActivity(
                                    Intent(
                                        Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                                        Uri.parse("package:$packageName")
                                    )
                                )
                                ok = true
                            } catch (e: Exception) {
                                ok = false
                            }
                        }
                        result.success(ok)
                    }
                    "openAppSettings" -> {
                        startActivity(
                            Intent(
                                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                                Uri.parse("package:$packageName")
                            )
                        )
                        result.success(true)
                    }
                    "openWifiSettings" -> {
                        startActivity(Intent(Settings.ACTION_WIFI_SETTINGS))
                        result.success(true)
                    }
                    // 让用户挑一个文件（导入证书 / 恢复备份都走这里）
                    "openDocument" -> {
                        if (pendingOpen != null) {
                            result.error("busy", "上一个文件选择器还没关", null)
                        } else {
                            pendingOpen = result
                            val mimes = call.argument<List<String>>("mimeTypes")
                                ?: listOf("*/*")
                            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                                addCategory(Intent.CATEGORY_OPENABLE)
                                type = "*/*"
                                putExtra(Intent.EXTRA_MIME_TYPES, mimes.toTypedArray())
                            }
                            try {
                                startActivityForResult(intent, reqOpenDoc)
                            } catch (e: Exception) {
                                pendingOpen = null
                                result.error("no_picker", e.message, null)
                            }
                        }
                    }
                    // 让用户选个地方保存（导出证书 / 备份 JSON）
                    "saveDocument" -> {
                        val name = call.argument<String>("name") ?: "molan.bin"
                        val mime = call.argument<String>("mime") ?: "application/octet-stream"
                        val b64 = call.argument<String>("base64") ?: ""
                        if (pendingSave != null) {
                            result.error("busy", "上一个保存对话框还没关", null)
                        } else {
                            pendingSave = result
                            pendingSaveName = name
                            // 内容先解码留在内存里：写盘要等用户选完路径
                            pendingSaveBytes = try {
                                android.util.Base64.decode(b64, android.util.Base64.DEFAULT)
                            } catch (e: Exception) {
                                ByteArray(0)
                            }
                            val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                                addCategory(Intent.CATEGORY_OPENABLE)
                                type = mime
                                putExtra(Intent.EXTRA_TITLE, name)
                            }
                            try {
                                startActivityForResult(intent, reqSaveDoc)
                            } catch (e: Exception) {
                                pendingSave = null
                                result.error("no_picker", e.message, null)
                            }
                        }
                    }
                    // 把根证书写到「下载」再用系统证书安装器打开：
                    // 应用没法直接把自己塞进系统信任库，只能走这一下用户确认
                    "installCa" -> {
                        val pem = call.argument<String>("pem")
                        if (pem.isNullOrBlank()) {
                            result.error("empty", "证书内容为空", null)
                        } else {
                            result.success(installCa(pem))
                        }
                    }
                    "canDrawOverlays" -> result.success(
                        Build.VERSION.SDK_INT < 23 || Settings.canDrawOverlays(this)
                    )
                    else -> result.notImplemented()
                }
            }
    }

    /** 当前需要的运行时权限清单：按系统版本只保留真正存在的。 */
    private fun wantedPermissions(): List<String> {
        val list = mutableListOf<String>()
        if (Build.VERSION.SDK_INT >= 33) list.add(Manifest.permission.POST_NOTIFICATIONS)
        if (Build.VERSION.SDK_INT <= 32) {
            list.add(Manifest.permission.READ_EXTERNAL_STORAGE)
        }
        if (Build.VERSION.SDK_INT <= 29) {
            list.add(Manifest.permission.WRITE_EXTERNAL_STORAGE)
        }
        // 抓包常驻通知（Android 14 起前台服务要声明类型，否则 startForeground 直接抛）
        if (Build.VERSION.SDK_INT >= 34) {
            list.add(Manifest.permission.FOREGROUND_SERVICE_DATA_SYNC)
            list.add(Manifest.permission.FOREGROUND_SERVICE_SPECIAL_USE)
        }
        return list
    }

    private fun permissionState(): Map<String, Boolean> {
        val out = mutableMapOf<String, Boolean>()
        for (p in wantedPermissions()) {
            out[p] = checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED
        }
        // 网络类权限是安装期授予的，用来确认清单是否真的写进去了
        out[Manifest.permission.INTERNET] = true
        out[Manifest.permission.ACCESS_NETWORK_STATE] = true
        // 「装新包」也是安装期权限，但用户可以在系统里单独关掉，得实际查一下
        out[Manifest.permission.REQUEST_INSTALL_PACKAGES] =
            Build.VERSION.SDK_INT < 26 || packageManager.canRequestPackageInstalls()
        // 「管理所有文件」是特殊权限，用 Environment 查，不能走 checkSelfPermission
        out["special.ALL_FILES"] =
            Build.VERSION.SDK_INT < 30 || Environment.isExternalStorageManager()
        // 悬浮窗：常驻抓包状态球用得上，同属特殊权限
        out["special.OVERLAY"] =
            Build.VERSION.SDK_INT < 23 || Settings.canDrawOverlays(this)
        // 电池优化白名单：不进白名单的话，息屏几分钟系统就把抓包前台服务掐了，
        // 表现是「合上屏再打开就没流量了」
        out["special.BATTERY"] = isIgnoringBatteryOptimizations()
        return out
    }

    /** 系统是否已经放过本应用（不再限制后台）。 */
    private fun isIgnoringBatteryOptimizations(): Boolean {
        if (Build.VERSION.SDK_INT < 23) return true
        val pm = getSystemService(POWER_SERVICE) as? PowerManager ?: return false
        return pm.isIgnoringBatteryOptimizations(packageName)
    }

    private fun requestAll(result: MethodChannel.Result) {
        val need = wantedPermissions()
            .filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        if (need.isEmpty()) {
            getSharedPreferences(prefsName, MODE_PRIVATE).edit()
                .putBoolean("perm_asked", true).apply()
            result.success(permissionState())
            return
        }
        pendingResult = result
        // 必须等窗口 resume 之后再弹：在 onCreate / 首帧里直接 requestPermissions，
        // 部分 ROM（vivo / MIUI）会静默丢掉，用户一个授权框都看不到。
        val permissions = need.toTypedArray()
        window.decorView.post {
            try {
                requestPermissions(permissions, requestCode)
            } catch (e: Exception) {
                pendingResult = null
                result.error("request_failed", e.message, null)
            }
        }
    }

    @Deprecated("Flutter 嵌入层仍走这条老回调")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        val uri: Uri? = data?.data
        when (requestCode) {
            reqOpenDoc -> {
                val cb = pendingOpen ?: return
                pendingOpen = null
                if (resultCode != RESULT_OK || uri == null) {
                    cb.success(null)
                    return
                }
                try {
                    val bytes = contentResolver.openInputStream(uri)?.use { it.readBytes() }
                        ?: ByteArray(0)
                    cb.success(
                        mapOf(
                            "name" to (queryName(uri) ?: "file.bin"),
                            "size" to bytes.size,
                            "base64" to android.util.Base64.encodeToString(
                                bytes, android.util.Base64.NO_WRAP
                            ),
                        )
                    )
                } catch (e: Exception) {
                    cb.error("read_failed", e.message, null)
                }
            }
            reqSaveDoc -> {
                val cb = pendingSave ?: return
                pendingSave = null
                if (resultCode != RESULT_OK || uri == null) {
                    cb.success(null)
                    return
                }
                try {
                    val bytes = pendingSaveBytes ?: ByteArray(0)
                    contentResolver.openOutputStream(uri)?.use { it.write(bytes) }
                    cb.success(
                        mapOf(
                            "uri" to uri.toString(),
                            "name" to pendingSaveName,
                            "size" to bytes.size,
                        )
                    )
                } catch (e: Exception) {
                    cb.error("write_failed", e.message, null)
                } finally {
                    pendingSaveBytes = null
                }
            }
        }
    }

    /** 查询选择器返回的显示文件名。 */
    private fun queryName(uri: Uri): String? {
        return try {
            contentResolver.query(uri, null, null, null, null)?.use { c ->
                val idx = c.getColumnIndex(android.provider.OpenableColumns.DISPLAY_NAME)
                if (idx >= 0 && c.moveToFirst()) c.getString(idx) else null
            } ?: uri.lastPathSegment
        } catch (e: Exception) {
            uri.lastPathSegment
        }
    }

    /** 写进「下载」，再交给系统证书安装器。 */
    private fun installCa(pem: String): Map<String, Any?> {
        if (Build.VERSION.SDK_INT < 29) {
            return mapOf(
                "ok" to false,
                "error" to "Android 10 以下请先用「导出证书」存成 .crt，再手动点开安装"
            )
        }
        return try {
            val name = "molan-req-ca.crt"
            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, name)
                put(MediaStore.Downloads.MIME_TYPE, "application/x-x509-ca-cert")
            }
            val uri = contentResolver.insert(
                MediaStore.Downloads.EXTERNAL_CONTENT_URI, values
            ) ?: return mapOf("ok" to false, "error" to "写不进下载目录")
            contentResolver.openOutputStream(uri)?.use { it.write(pem.toByteArray()) }
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(uri, "application/x-x509-ca-cert")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            startActivity(intent)
            mapOf(
                "ok" to true,
                "path" to "下载/$name",
                "note" to "系统证书安装器已打开，按提示确认即可"
            )
        } catch (e: Exception) {
            mapOf("ok" to false, "error" to (e.message ?: e.toString()))
        }
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode != this.requestCode) return
        getSharedPreferences(prefsName, MODE_PRIVATE).edit()
            .putBoolean("perm_asked", true).apply()
        pendingResult?.success(permissionState())
        pendingResult = null
    }
}
