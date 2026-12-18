package __PACKAGE__

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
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
        return out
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
