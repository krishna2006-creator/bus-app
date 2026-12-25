package com.agni.bus.tracker
    
import android.content.Intent
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "agni/location_sharing")
            .setMethodCallHandler { call, result ->
                when (call.method) {
                    "start" -> {
                        val busId = call.argument<Number>("busId")?.toLong()
                        val apiBaseUrl = call.argument<String>("apiBaseUrl")
                        val authToken = call.argument<String>("authToken")
                        if (busId == null || apiBaseUrl.isNullOrBlank() || authToken.isNullOrBlank()) {
                            result.error("invalid_arguments", "Location-sharing setup is incomplete.", null)
                            return@setMethodCallHandler
                        }

                        val intent = Intent(this, LocationSharingService::class.java).apply {
                            putExtra(LocationSharingService.EXTRA_BUS_ID, busId)
                            putExtra(LocationSharingService.EXTRA_API_BASE_URL, apiBaseUrl)
                            putExtra(LocationSharingService.EXTRA_AUTH_TOKEN, authToken)
                        }
                        try {
                            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
                                startForegroundService(intent)
                            } else {
                                startService(intent)
                            }
                            result.success(null)
                        } catch (error: Exception) {
                            result.error("service_start_failed", error.message, null)
                        }
                    }
                    "stop" -> {
                        stopService(Intent(this, LocationSharingService::class.java))
                        result.success(null)
                    }
                    else -> result.notImplemented()
                }
            }
    }
}
