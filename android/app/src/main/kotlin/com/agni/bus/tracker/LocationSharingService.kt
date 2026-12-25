package com.agni.bus.tracker

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.util.Log
import androidx.core.app.NotificationCompat
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

class LocationSharingService : Service(), LocationListener {
    companion object {
        const val EXTRA_BUS_ID = "bus_id"
        const val EXTRA_API_BASE_URL = "api_base_url"
        const val EXTRA_AUTH_TOKEN = "auth_token"
        private const val TAG = "LocationSharingService"
        private const val CHANNEL_ID = "live_location_sharing"
        private const val NOTIFICATION_ID = 8201
        private const val PREFS_NAME = "location_sharing"
        private const val PREF_ACTIVE = "active"
        private const val PREF_BUS_ID = "bus_id"
        private const val PREF_API_BASE_URL = "api_base_url"
        private const val PREF_AUTH_TOKEN = "auth_token"
    }

    private val uploader = Executors.newSingleThreadExecutor()
    private val uploadInProgress = AtomicBoolean(false)
    private val retryHandler = Handler(Looper.getMainLooper())
    private var lastLocation: Location? = null
    private var locationManager: LocationManager? = null
    private var busId: Long = -1
    private var apiBaseUrl = ""
    private var authToken = ""
    private val retryUpload = object : Runnable {
        override fun run() {
            val location = lastLocation
            if (location != null && System.currentTimeMillis() - location.time < 60_000L) {
                enqueueUpload(location)
            }
            retryHandler.postDelayed(this, 30_000L)
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val preferences = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        busId = intent?.getLongExtra(EXTRA_BUS_ID, -1)
            ?: preferences.getLong(PREF_BUS_ID, -1)
        apiBaseUrl = intent?.getStringExtra(EXTRA_API_BASE_URL)
            ?: preferences.getString(PREF_API_BASE_URL, "").orEmpty()
        authToken = intent?.getStringExtra(EXTRA_AUTH_TOKEN)
            ?: preferences.getString(PREF_AUTH_TOKEN, "").orEmpty()

        if (intent == null && !preferences.getBoolean(PREF_ACTIVE, false)) {
            stopSelf(startId)
            return START_NOT_STICKY
        }
        if (busId < 0 || apiBaseUrl.isBlank() || authToken.isBlank()) {
            Log.e(TAG, "Cannot start location sharing without bus and authentication details")
            stopSelf(startId)
            return START_NOT_STICKY
        }

        preferences.edit()
            .putBoolean(PREF_ACTIVE, true)
            .putLong(PREF_BUS_ID, busId)
            .putString(PREF_API_BASE_URL, apiBaseUrl)
            .putString(PREF_AUTH_TOKEN, authToken)
            .apply()

        createNotificationChannel()
        startForeground(NOTIFICATION_ID, buildNotification())
        retryHandler.removeCallbacks(retryUpload)
        retryHandler.postDelayed(retryUpload, 30_000L)

        try {
            locationManager = getSystemService(Context.LOCATION_SERVICE) as LocationManager
            val provider = when {
                locationManager?.isProviderEnabled(LocationManager.GPS_PROVIDER) == true ->
                    LocationManager.GPS_PROVIDER
                locationManager?.isProviderEnabled(LocationManager.NETWORK_PROVIDER) == true ->
                    LocationManager.NETWORK_PROVIDER
                else -> throw IllegalStateException("No location provider is enabled")
            }
            locationManager?.removeUpdates(this)
            locationManager?.requestLocationUpdates(
                provider,
                5_000L,
                5f,
                this,
                mainLooper
            )
        } catch (error: SecurityException) {
            Log.e(TAG, "Location permission was revoked while sharing", error)
            stopSelf(startId)
        } catch (error: IllegalArgumentException) {
            Log.e(TAG, "GPS provider is unavailable", error)
            stopSelf(startId)
        } catch (error: IllegalStateException) {
            Log.e(TAG, "No location provider is enabled", error)
            stopSelf(startId)
        }
        return START_STICKY
    }

    override fun onLocationChanged(location: Location) {
        lastLocation = location
        enqueueUpload(location)
    }

    private fun enqueueUpload(location: Location) {
        if (!uploadInProgress.compareAndSet(false, true)) return
        val latitude = location.latitude
        val longitude = location.longitude
        val speed = if (location.hasSpeed()) location.speed * 3.6 else 0.0
        uploader.execute {
            try {
                uploadLocation(latitude, longitude, speed)
            } finally {
                uploadInProgress.set(false)
            }
        }
    }

    private fun uploadLocation(latitude: Double, longitude: Double, speed: Double) {
        var connection: HttpURLConnection? = null
        try {
            connection = URL("$apiBaseUrl/buses/public-location").openConnection() as HttpURLConnection
            connection.requestMethod = "POST"
            connection.connectTimeout = 8_000
            connection.readTimeout = 8_000
            connection.doOutput = true
            connection.setRequestProperty("Content-Type", "application/json")
            connection.setRequestProperty("Authorization", "Bearer $authToken")
            val body = JSONObject()
                .put("bus_id", busId)
                .put("latitude", latitude)
                .put("longitude", longitude)
                .put("speed", speed)
                .put("is_public", true)
                .toString()
            connection.outputStream.use { it.write(body.toByteArray(Charsets.UTF_8)) }
            val status = connection.responseCode
            if (status !in 200..299) {
                Log.e(TAG, "Location upload failed with HTTP $status")
            }
        } catch (error: Exception) {
            Log.e(TAG, "Could not upload background location", error)
        } finally {
            connection?.disconnect()
        }
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val channel = NotificationChannel(
            CHANNEL_ID,
            "Live location sharing",
            NotificationManager.IMPORTANCE_LOW
        ).apply {
            description = "Shown while your live location is being shared"
        }
        (getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager)
            .createNotificationChannel(channel)
    }

    private fun buildNotification(): Notification =
        NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_menu_mylocation)
            .setContentTitle("Location sharing is active")
            .setContentText("Your live location is shared until you stop it in the app.")
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .build()

    override fun onDestroy() {
        retryHandler.removeCallbacks(retryUpload)
        locationManager?.removeUpdates(this)
        getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putBoolean(PREF_ACTIVE, false)
            .apply()
        uploader.shutdown()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null
}
