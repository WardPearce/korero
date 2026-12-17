package app.korero.chat.mobile

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.ResultReceiver
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.core.content.ContextCompat
import app.tauri.PermissionState
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

@InvokeArg
class CredentialArgs {
    lateinit var key: String
    var value: String? = null
}

@InvokeArg
class CallAudioArgs {
    var microphone: Boolean = false
    var on: Boolean = false
}

@TauriPlugin(permissions = [
    Permission(strings = [Manifest.permission.RECORD_AUDIO], alias = "microphone")
])
class KoreroHost(private val host: Activity) : Plugin(host) {
    private val preferences = host.getSharedPreferences("secure-credentials", Context.MODE_PRIVATE)
    private val keyAlias = "app.korero.chat.credentials"

    @Synchronized
    private fun secretKey(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        return (store.getKey(keyAlias, null) as? SecretKey) ?: KeyGenerator
            .getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
            .apply {
                init(KeyGenParameterSpec.Builder(keyAlias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build())
            }.generateKey()
    }

    @Command
    fun readCredential(invoke: Invoke) {
        credential(invoke) { args ->
            val sealed = preferences.getString(args.key, null) ?: return@credential JSObject()
            val bytes = Base64.decode(sealed, Base64.NO_WRAP)
            require(bytes.size > 12)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, secretKey(), GCMParameterSpec(128, bytes.copyOfRange(0, 12)))
            cipher.updateAAD(args.key.toByteArray())
            JSObject().apply { put("value", cipher.doFinal(bytes, 12, bytes.size - 12).decodeToString()) }
        }
    }

    @Command
    fun writeCredential(invoke: Invoke) {
        credential(invoke) { args ->
            val value = requireNotNull(args.value)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, secretKey())
            cipher.updateAAD(args.key.toByteArray())
            val sealed = Base64.encodeToString(cipher.iv + cipher.doFinal(value.toByteArray()), Base64.NO_WRAP)
            check(preferences.edit().putString(args.key, sealed).commit())
            JSObject()
        }
    }

    @Command
    fun deleteCredential(invoke: Invoke) {
        credential(invoke) { args ->
            check(preferences.edit().remove(args.key).commit())
            JSObject()
        }
    }

    private fun credential(invoke: Invoke, block: (CredentialArgs) -> JSObject) {
        try {
            invoke.resolve(block(invoke.parseArgs(CredentialArgs::class.java)))
        } catch (failure: Exception) {
            invoke.reject("Could not access the system credential store")
        }
    }

    @Command
    fun startCall(invoke: Invoke) {
        val microphone = invoke.parseArgs(CallAudioArgs::class.java).microphone
        if (microphone && getPermissionState("microphone") != PermissionState.GRANTED) {
            requestPermissionForAlias("microphone", invoke, "microphoneResult")
        } else {
            startService(invoke, microphone)
        }
    }

    @PermissionCallback
    fun microphoneResult(invoke: Invoke) {
        if (getPermissionState("microphone") == PermissionState.GRANTED) startService(invoke, true)
        else invoke.reject("Microphone permission was denied")
    }

    private fun startService(invoke: Invoke, microphone: Boolean) {
        val context = host.applicationContext
        val ready = object : ResultReceiver(Handler(Looper.getMainLooper())) {
            override fun onReceiveResult(resultCode: Int, resultData: Bundle?) {
                if (resultCode == Activity.RESULT_OK) invoke.resolve()
                else invoke.reject("Background call audio could not start. Reopen the app and rejoin the channel.")
            }
        }
        try {
            ContextCompat.startForegroundService(context, Intent(context, CallAudioService::class.java)
                .putExtra(CallAudioService.MICROPHONE, microphone).putExtra(CallAudioService.READY, ready))
        } catch (error: RuntimeException) {
            invoke.reject("Background call audio could not start. Reopen the app and rejoin the channel.")
        }
    }

    @Command
    fun stopCall(invoke: Invoke) {
        host.stopService(Intent(host, CallAudioService::class.java))
        routeToSpeaker(false)
        invoke.resolve()
    }

    @Command
    fun setSpeaker(invoke: Invoke) {
        if (routeToSpeaker(invoke.parseArgs(CallAudioArgs::class.java).on)) invoke.resolve()
        else invoke.reject("This device has no loudspeaker for calls.")
    }

    @Suppress("DEPRECATION")
    private fun routeToSpeaker(on: Boolean): Boolean {
        val audio = host.getSystemService(AudioManager::class.java) ?: return false
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            if (!on) {
                audio.clearCommunicationDevice()
                return true
            }
            val speaker = audio.availableCommunicationDevices.firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER }
                ?: return false
            return audio.setCommunicationDevice(speaker)
        }
        audio.isSpeakerphoneOn = on
        return true
    }
}
