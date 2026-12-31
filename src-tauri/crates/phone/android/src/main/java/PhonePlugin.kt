package com.businessmanager.phone

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.print.PrintAttributes
import android.print.PrintManager
import android.provider.OpenableColumns
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.view.ViewGroup
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.ActivityResult
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

@InvokeArg class DataArgs { lateinit var data: String }
@InvokeArg class OpenArgs { lateinit var address: String }
@InvokeArg class ShareArgs { lateinit var path: String; lateinit var kind: String }
@InvokeArg class PickArgs { lateinit var folder: String }
@InvokeArg class PrintArgs { lateinit var title: String }

private const val KEY = "business-manager"
private const val NONCE = 12
private const val TAG_BITS = 128

/** Only Rust calls these. The page has no permission for them. */
@TauriPlugin
class PhonePlugin(first: Activity) : Plugin(first) {
    // Android may close the window and open it again while the program goes on.
    private var activity: Activity = first

    override fun load(webView: WebView) {
        (webView.context as? Activity)?.let { activity = it }
        activity.runOnUiThread { keepClear() }
    }

    override fun onResume(activity: AppCompatActivity) {
        if (activity !== this.activity) {
            this.activity = activity
            reopened = true
            back.remove()
            activity.onBackPressedDispatcher.addCallback(activity, back)
        }
        keepClear()
    }

    // Tauri goes back only in the window that was open first.
    private var reopened = false
    private val back = object : OnBackPressedCallback(false) {
        override fun handleOnBackPressed() {
            page()?.goBack()
        }
    }

    override fun onWebViewHistoryChanged(webView: WebView) {
        if (webView.context === activity) back.isEnabled = reopened && webView.canGoBack()
    }

    /** The page keeps clear of the clock, the camera, the navigation bar and the keyboard. */
    private fun keepClear() {
        val frame = frame()
        frame.setBackgroundColor(Color.rgb(1, 48, 30))
        // White signs on the dark green.
        WindowCompat.getInsetsController(activity.window, frame).apply {
            isAppearanceLightStatusBars = false
            isAppearanceLightNavigationBars = false
        }
        ViewCompat.setOnApplyWindowInsetsListener(frame) { view, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
            val keys = insets.getInsets(WindowInsetsCompat.Type.ime())
            view.setPadding(bars.left, bars.top, bars.right, maxOf(bars.bottom, keys.bottom))
            WindowInsetsCompat.CONSUMED
        }
        ViewCompat.requestApplyInsets(frame)
    }

    private fun frame(): ViewGroup = activity.findViewById(android.R.id.content)

    private fun page(from: ViewGroup = frame()): WebView? {
        for (at in 0 until from.childCount) {
            when (val view = from.getChildAt(at)) {
                is WebView -> return view
                is ViewGroup -> page(view)?.let { return it }
            }
        }
        return null
    }

    /** Runs one request, and answers with its problem instead of closing the program. */
    private fun answer(invoke: Invoke, work: () -> JSObject) {
        try {
            invoke.resolve(work())
        } catch (problem: Exception) {
            invoke.reject(problem.message ?: problem.javaClass.simpleName)
        }
    }

    // The key is made inside the phone's key store and cannot be read out of it.
    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(KEY, null) as? SecretKey)?.let { return it }
        val maker = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        maker.init(
            KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        )
        return maker.generateKey()
    }

    @Command
    fun protect(invoke: Invoke) = answer(invoke) {
        val plain = Base64.decode(invoke.parseArgs(DataArgs::class.java).data, Base64.NO_WRAP)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val locked = cipher.iv + cipher.doFinal(plain)
        plain.fill(0)
        JSObject().put("data", Base64.encodeToString(locked, Base64.NO_WRAP))
    }

    @Command
    fun unprotect(invoke: Invoke) = answer(invoke) {
        val locked = Base64.decode(invoke.parseArgs(DataArgs::class.java).data, Base64.NO_WRAP)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, locked, 0, NONCE))
        val plain = cipher.doFinal(locked, NONCE, locked.size - NONCE)
        val text = Base64.encodeToString(plain, Base64.NO_WRAP)
        plain.fill(0)
        JSObject().put("data", text)
    }

    @Command
    fun open(invoke: Invoke) = answer(invoke) {
        val address = Uri.parse(invoke.parseArgs(OpenArgs::class.java).address)
        val action = if (address.scheme == "mailto") Intent.ACTION_SENDTO else Intent.ACTION_VIEW
        activity.startActivity(Intent(action, address).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        JSObject()
    }

    @Command
    fun share(invoke: Invoke) = answer(invoke) {
        val args = invoke.parseArgs(ShareArgs::class.java)
        val file = FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", File(args.path))
        val send = Intent(Intent.ACTION_SEND)
            .setType(args.kind)
            .putExtra(Intent.EXTRA_STREAM, file)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        send.clipData = ClipData.newRawUri(null, file)
        activity.startActivity(Intent.createChooser(send, File(args.path).name))
        JSObject()
    }

    @Command
    fun pick(invoke: Invoke) {
        try {
            val choose = Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*")
            startActivityForResult(invoke, choose, "picked")
        } catch (problem: ActivityNotFoundException) {
            invoke.reject(problem.message ?: "no app can choose files")
        }
    }

    @ActivityCallback
    fun picked(invoke: Invoke, result: ActivityResult) {
        val chosen = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || chosen == null) {
            invoke.resolve(JSObject())
            return
        }
        // A large file may not hold up the screen.
        Thread {
            answer(invoke) {
                val folder = File(invoke.parseArgs(PickArgs::class.java).folder).apply { mkdirs() }
                val copy = File(folder, nameOf(chosen))
                activity.contentResolver.openInputStream(chosen)!!.use { from -> copy.outputStream().use { from.copyTo(it) } }
                JSObject().put("path", copy.absolutePath)
            }
        }.start()
    }

    private fun nameOf(file: Uri): String {
        val name = activity.contentResolver.query(file, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }
        // Another app gave this name, so it may not lead out of the folder.
        return (name ?: "file").replace(Regex("[/\\\\]"), "_").trimStart('.').ifEmpty { "file" }
    }

    @Command
    fun print(invoke: Invoke) {
        val title = invoke.parseArgs(PrintArgs::class.java).title
        activity.runOnUiThread {
            answer(invoke) {
                val printer = activity.getSystemService(Context.PRINT_SERVICE) as PrintManager
                printer.print(title, page()!!.createPrintDocumentAdapter(title), PrintAttributes.Builder().build())
                JSObject()
            }
        }
    }
}
