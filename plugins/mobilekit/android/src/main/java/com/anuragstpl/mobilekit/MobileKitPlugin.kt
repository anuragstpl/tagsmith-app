package com.anuragstpl.mobilekit

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.net.wifi.WifiNetworkSuggestion
import android.nfc.NdefMessage
import android.nfc.NfcAdapter
import android.nfc.Tag
import android.nfc.tech.MifareClassic
import android.nfc.tech.Ndef
import android.nfc.tech.NdefFormatable
import android.nfc.tech.NfcA
import android.os.Bundle
import android.util.Base64
import android.view.HapticFeedbackConstants
import android.os.Build
import android.provider.Settings
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.WebView
import android.widget.FrameLayout
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.google.android.gms.ads.AdRequest
import com.google.android.gms.ads.AdSize
import com.google.android.gms.ads.AdView
import com.google.android.gms.ads.MobileAds
import com.google.android.play.core.review.ReviewManagerFactory
import java.io.File

@InvokeArg
class BannerArgs {
    var adUnitId: String = ""
    var background: String? = null
}

@InvokeArg
class BarsArgs {
    var dark: Boolean = false
}

@InvokeArg
class AwakeArgs {
    var on: Boolean = false
}

@InvokeArg
class NfcModeArgs {
    var mode: String = "read"
    var data: String = ""
    var lock: Boolean = false
    var many: Boolean = false
}

@InvokeArg
class UriArgs {
    var uri: String = ""
}

@InvokeArg
class WifiArgs {
    var ssid: String = ""
    var password: String = ""
    var auth: String = "wpa"
}

@InvokeArg
class FileArgs {
    var path: String = ""
    var mime: String = ""
}

@InvokeArg
class TextArgs {
    var text: String = ""
}

@InvokeArg
class ShareArgs {
    var paths: Array<String> = arrayOf()
    var uris: Array<String> = arrayOf()
    var mime: String = "*/*"
    var title: String = ""
}

/**
 * Native helpers for the app's web screens.
 *
 * Layout and banner: the app draws edge to edge, so the screens need to know how much
 * room the status bar, navigation bar and banner take: that is the `layout` object
 * (`top`, `bottom`, `banner`, in CSS pixels), sent as an event whenever it changes.
 */
@TauriPlugin
class MobileKitPlugin(private val activity: Activity) : Plugin(activity) {
    private var bannerBox: FrameLayout? = null
    private var adView: AdView? = null
    private var adsStarted = false
    private var insetTop = 0
    private var insetBottom = 0
    private var bannerHeight = 0

    private val density: Float
        get() = activity.resources.displayMetrics.density

    override fun load(webView: WebView) {
        super.load(webView)
        ViewCompat.setOnApplyWindowInsetsListener(webView) { _, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
            )
            insetTop = bars.top
            insetBottom = bars.bottom
            bannerBox?.let { box ->
                (box.layoutParams as? FrameLayout.LayoutParams)?.let {
                    it.bottomMargin = insetBottom
                    box.layoutParams = it
                }
            }
            sendLayout()
            insets
        }
        webView.post { ViewCompat.requestApplyInsets(webView) }
        adapter = NfcAdapter.getDefaultAdapter(activity)
        enableReader()
    }

    // ---- NFC -------------------------------------------------------------------------------
    //
    // While the app is on screen, reader mode is on: every tag held to the phone comes
    // here (not to the system's tag handler). In "read" mode its NDEF message is sent to
    // the screens as a `tag` event; in "write" / "erase" mode the waiting message is
    // written and a `written` event reports how it went.

    private var adapter: NfcAdapter? = null
    @Volatile private var nfcMode = "read"
    @Volatile private var writeData: ByteArray? = null
    @Volatile private var writeLock = false
    @Volatile private var writeMany = false
    private val emptyNdef = byteArrayOf(0xD0.toByte(), 0, 0)

    private fun enableReader() {
        val a = adapter ?: return
        if (!a.isEnabled) return
        try {
            val flags = NfcAdapter.FLAG_READER_NFC_A or NfcAdapter.FLAG_READER_NFC_B or
                NfcAdapter.FLAG_READER_NFC_F or NfcAdapter.FLAG_READER_NFC_V
            val extras = Bundle().apply { putInt(NfcAdapter.EXTRA_READER_PRESENCE_CHECK_DELAY, 250) }
            a.enableReaderMode(activity, { tag -> onTag(tag) }, flags, extras)
        } catch (_: Exception) {
        }
    }

    private fun disableReader() {
        try {
            adapter?.disableReaderMode(activity)
        } catch (_: Exception) {
        }
    }

    @Command
    fun nfcState(invoke: Invoke) {
        val a = adapter
        if (a != null && a.isEnabled) activity.runOnUiThread { enableReader() }
        invoke.resolve(JSObject().apply {
            put("supported", a != null)
            put("enabled", a?.isEnabled == true)
        })
    }

    @Command
    fun nfcMode(invoke: Invoke) {
        val args = invoke.parseArgs(NfcModeArgs::class.java)
        writeData = if (args.data.isNotEmpty()) Base64.decode(args.data, Base64.NO_WRAP) else null
        writeLock = args.lock
        writeMany = args.many
        nfcMode = args.mode
        invoke.resolve()
    }

    @Command
    fun openNfcSettings(invoke: Invoke) {
        activity.runOnUiThread {
            try {
                activity.startActivity(Intent(Settings.ACTION_NFC_SETTINGS))
            } catch (_: Exception) {
                activity.startActivity(Intent(Settings.ACTION_WIRELESS_SETTINGS))
            }
            invoke.resolve()
        }
    }

    private fun haptic() {
        activity.runOnUiThread {
            activity.window.decorView.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        }
    }

    private fun hex(b: ByteArray) = b.joinToString(":") { "%02X".format(it) }

    private fun tagType(tag: Tag): String {
        val techs = tag.techList.map { it.substringAfterLast('.') }
        if ("MifareUltralight" in techs) {
            val nfca = NfcA.get(tag)
            try {
                nfca.connect()
                val v = nfca.transceive(byteArrayOf(0x60))
                if (v.size >= 8 && v[1].toInt() == 0x04 && v[2].toInt() == 0x04) {
                    return when (v[6].toInt()) {
                        0x0B -> "NTAG210"
                        0x0E -> "NTAG212"
                        0x0F -> "NTAG213"
                        0x11 -> "NTAG215"
                        0x13 -> "NTAG216"
                        else -> "NTAG"
                    }
                }
                if (v.size >= 8 && v[2].toInt() == 0x03) return "MIFARE Ultralight EV1"
            } catch (_: Exception) {
            } finally {
                try { nfca.close() } catch (_: Exception) {}
            }
            return "MIFARE Ultralight"
        }
        if ("MifareClassic" in techs) {
            val size = try { MifareClassic.get(tag)?.size ?: 0 } catch (_: Exception) { 0 }
            return when (size) {
                MifareClassic.SIZE_1K -> "MIFARE Classic 1K"
                MifareClassic.SIZE_4K -> "MIFARE Classic 4K"
                else -> "MIFARE Classic"
            }
        }
        if ("IsoDep" in techs) return "ISO 14443-4"
        if ("NfcV" in techs) return "ISO 15693 (NFC-V)"
        if ("NfcF" in techs) return "FeliCa"
        if ("NfcB" in techs) return "ISO 14443-3B"
        return "NFC tag"
    }

    private fun forumType(t: String?): String = when (t) {
        Ndef.NFC_FORUM_TYPE_1 -> "NFC Forum Type 1"
        Ndef.NFC_FORUM_TYPE_2 -> "NFC Forum Type 2"
        Ndef.NFC_FORUM_TYPE_3 -> "NFC Forum Type 3"
        Ndef.NFC_FORUM_TYPE_4 -> "NFC Forum Type 4"
        Ndef.MIFARE_CLASSIC -> "MIFARE Classic"
        null -> "Not formatted"
        else -> t.substringAfterLast('.')
    }

    private fun onTag(tag: Tag) {
        val info = JSObject()
        info.put("uid", hex(tag.id ?: ByteArray(0)))
        info.put("tagType", tagType(tag))
        val ndef = Ndef.get(tag)
        info.put("tech", forumType(ndef?.type))
        info.put("capacity", ndef?.maxSize ?: 0)
        info.put("writable", ndef?.isWritable ?: (NdefFormatable.get(tag) != null))
        info.put("formatted", ndef != null)
        val mode = nfcMode
        if (mode == "write" || mode == "erase") {
            val data = if (mode == "erase") emptyNdef else writeData
            val err = if (data == null) "Nothing to write" else writeTag(tag, data)
            info.put("ok", err == null)
            if (err != null) info.put("error", err)
            if (err == null && !writeMany) nfcMode = "read"
            if (err == null) info.put("capacity", Ndef.get(tag)?.maxSize ?: ndef?.maxSize ?: 0)
            haptic()
            trigger("written", info)
            return
        }
        if (mode != "read") return
        var bytes = ByteArray(0)
        if (ndef != null) {
            try {
                ndef.connect()
                bytes = ndef.ndefMessage?.toByteArray() ?: ByteArray(0)
            } catch (_: Exception) {
                bytes = ndef.cachedNdefMessage?.toByteArray() ?: ByteArray(0)
            } finally {
                try { ndef.close() } catch (_: Exception) {}
            }
        }
        info.put("raw", Base64.encodeToString(bytes, Base64.NO_WRAP))
        haptic()
        trigger("tag", info)
    }

    /** Writes a message; returns null when done, or what went wrong. */
    private fun writeTag(tag: Tag, data: ByteArray): String? {
        return try {
            val msg = NdefMessage(data)
            val ndef = Ndef.get(tag)
            if (ndef != null) {
                ndef.connect()
                try {
                    if (!ndef.isWritable) return "This tag is locked (read-only)"
                    if (msg.byteArrayLength > ndef.maxSize) return "Too much for this tag: ${msg.byteArrayLength} of ${ndef.maxSize} bytes"
                    ndef.writeNdefMessage(msg)
                    if (writeLock) {
                        if (!ndef.canMakeReadOnly() || !ndef.makeReadOnly()) return "Written, but this tag can't be locked"
                    }
                } finally {
                    try { ndef.close() } catch (_: Exception) {}
                }
                null
            } else {
                val fmt = NdefFormatable.get(tag) ?: return "This tag can't hold NDEF data"
                fmt.connect()
                try {
                    if (writeLock) fmt.formatReadOnly(msg) else fmt.format(msg)
                } finally {
                    try { fmt.close() } catch (_: Exception) {}
                }
                null
            }
        } catch (e: android.nfc.TagLostException) {
            "The tag moved away. Hold it still until it's written"
        } catch (e: java.io.IOException) {
            "Couldn't write. Hold the tag still and try again"
        } catch (e: Exception) {
            e.message ?: "Couldn't write this tag"
        }
    }

    // ---- Acting on what a tag holds ------------------------------------------------------------

    @Command
    fun openUri(invoke: Invoke) {
        val args = invoke.parseArgs(UriArgs::class.java)
        activity.runOnUiThread {
            try {
                activity.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(args.uri)))
                invoke.resolve()
            } catch (e: Exception) {
                invoke.reject("No app on this phone can open that")
            }
        }
    }

    /** Offers the network to the system's "save this Wi-Fi network?" dialog (Android 11+). */
    @Command
    fun joinWifi(invoke: Invoke) {
        val args = invoke.parseArgs(WifiArgs::class.java)
        activity.runOnUiThread {
            try {
                if (Build.VERSION.SDK_INT >= 30 && args.auth != "wep") {
                    val b = WifiNetworkSuggestion.Builder().setSsid(args.ssid)
                    if (args.auth == "wpa") b.setWpa2Passphrase(args.password)
                    val list = ArrayList<WifiNetworkSuggestion>()
                    list.add(b.build())
                    val intent = Intent(Settings.ACTION_WIFI_ADD_NETWORKS)
                    intent.putParcelableArrayListExtra(Settings.EXTRA_WIFI_NETWORK_LIST, list)
                    activity.startActivity(intent)
                    invoke.resolve(JSObject().apply { put("fallback", false) })
                } else {
                    copy(args.password)
                    activity.startActivity(Intent(Settings.ACTION_WIFI_SETTINGS))
                    invoke.resolve(JSObject().apply { put("fallback", true) })
                }
            } catch (e: Exception) {
                invoke.reject(e.message ?: "Could not open Wi-Fi settings")
            }
        }
    }

    @Command
    fun openFile(invoke: Invoke) {
        val args = invoke.parseArgs(FileArgs::class.java)
        activity.runOnUiThread {
            try {
                val uri = FileProvider.getUriForFile(activity, activity.packageName + ".fileprovider", File(args.path))
                val intent = Intent(Intent.ACTION_VIEW).apply {
                    setDataAndType(uri, args.mime)
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
                activity.startActivity(intent)
                invoke.resolve()
            } catch (e: Exception) {
                invoke.reject("No app on this phone can open that")
            }
        }
    }

    private fun copy(text: String) {
        val cm = activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText("Tagsmith", text))
    }

    @Command
    fun copyText(invoke: Invoke) {
        val args = invoke.parseArgs(TextArgs::class.java)
        activity.runOnUiThread {
            copy(args.text)
            invoke.resolve()
        }
    }

    // ---- Layout and banner ----------------------------------------------------------

    private fun layout(): JSObject {
        val d = density
        val showing = bannerBox?.visibility == View.VISIBLE
        return JSObject().apply {
            put("top", insetTop / d)
            put("bottom", insetBottom / d)
            put("banner", if (showing) bannerHeight / d else 0f)
        }
    }

    private fun sendLayout() = trigger("layout", layout())

    @Command
    fun getLayout(invoke: Invoke) {
        activity.runOnUiThread { invoke.resolve(layout()) }
    }

    @Command
    fun showBanner(invoke: Invoke) {
        val args = invoke.parseArgs(BannerArgs::class.java)
        activity.runOnUiThread {
            try {
                if (!adsStarted) {
                    MobileAds.initialize(activity) {}
                    adsStarted = true
                }
                var box = bannerBox
                if (box == null) {
                    box = FrameLayout(activity)
                    val lp = FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT,
                        Gravity.BOTTOM
                    )
                    lp.bottomMargin = insetBottom
                    activity.findViewById<ViewGroup>(android.R.id.content).addView(box, lp)

                    val widthDp = (activity.resources.displayMetrics.widthPixels / density).toInt()
                    val size = AdSize.getCurrentOrientationAnchoredAdaptiveBannerAdSize(activity, widthDp)
                    val ad = AdView(activity)
                    ad.adUnitId = args.adUnitId
                    ad.setAdSize(size)
                    box.addView(
                        ad,
                        FrameLayout.LayoutParams(
                            ViewGroup.LayoutParams.WRAP_CONTENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT,
                            Gravity.CENTER_HORIZONTAL
                        )
                    )
                    bannerHeight = size.getHeightInPixels(activity)
                    box.minimumHeight = bannerHeight
                    ad.loadAd(AdRequest.Builder().build())
                    bannerBox = box
                    adView = ad
                }
                args.background?.let { c -> runCatching { box.setBackgroundColor(Color.parseColor(c)) } }
                box.visibility = View.VISIBLE
                adView?.resume()
                sendLayout()
                invoke.resolve(layout())
            } catch (e: Exception) {
                invoke.reject(e.message ?: "Could not show the banner")
            }
        }
    }

    @Command
    fun hideBanner(invoke: Invoke) {
        activity.runOnUiThread {
            bannerBox?.visibility = View.GONE
            adView?.pause()
            sendLayout()
            invoke.resolve(layout())
        }
    }

    @Command
    fun setSystemBars(invoke: Invoke) {
        val args = invoke.parseArgs(BarsArgs::class.java)
        activity.runOnUiThread {
            val c = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
            c.isAppearanceLightStatusBars = !args.dark
            c.isAppearanceLightNavigationBars = !args.dark
            invoke.resolve()
        }
    }

    /**
     * Google Play's in-app review card. Google decides whether it actually appears
     * (it caps how often a person sees it), so this always resolves, shown or not.
     */
    @Command
    fun requestReview(invoke: Invoke) {
        activity.runOnUiThread {
            try {
                val manager = ReviewManagerFactory.create(activity)
                manager.requestReviewFlow().addOnCompleteListener { request ->
                    if (request.isSuccessful) {
                        manager.launchReviewFlow(activity, request.result)
                            .addOnCompleteListener { invoke.resolve() }
                    } else {
                        invoke.resolve()
                    }
                }
            } catch (e: Exception) {
                invoke.resolve()
            }
        }
    }

    @Command
    fun keepAwake(invoke: Invoke) {
        val args = invoke.parseArgs(AwakeArgs::class.java)
        activity.runOnUiThread {
            if (args.on) {
                activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            } else {
                activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            }
            invoke.resolve()
        }
    }

    @Command
    fun deviceInfo(invoke: Invoke) {
        invoke.resolve(JSObject().apply {
            put("sdk", Build.VERSION.SDK_INT)
            put("model", "${Build.MANUFACTURER} ${Build.MODEL}")
        })
    }

    /** Opens the share sheet for files in the app's folders and/or content URIs. */
    @Command
    fun shareFiles(invoke: Invoke) {
        val args = invoke.parseArgs(ShareArgs::class.java)
        activity.runOnUiThread {
            try {
                val list = ArrayList<Uri>()
                val authority = activity.packageName + ".fileprovider"
                for (p in args.paths) list.add(FileProvider.getUriForFile(activity, authority, File(p)))
                for (u in args.uris) list.add(Uri.parse(u))
                if (list.isEmpty()) {
                    invoke.reject("Nothing to share")
                    return@runOnUiThread
                }
                val intent = if (list.size == 1) {
                    Intent(Intent.ACTION_SEND).apply { putExtra(Intent.EXTRA_STREAM, list[0]) }
                } else {
                    Intent(Intent.ACTION_SEND_MULTIPLE).apply { putParcelableArrayListExtra(Intent.EXTRA_STREAM, list) }
                }
                intent.type = args.mime
                val clip = ClipData.newUri(activity.contentResolver, "files", list[0])
                list.drop(1).forEach { clip.addItem(ClipData.Item(it)) }
                intent.clipData = clip
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                activity.startActivity(Intent.createChooser(intent, args.title.ifBlank { null }))
                invoke.resolve()
            } catch (e: Exception) {
                invoke.reject(e.message ?: "Could not share")
            }
        }
    }

    /** Opens this app's page in the phone's settings. */
    @Command
    fun openSettings(invoke: Invoke) {
        activity.runOnUiThread {
            val intent = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", activity.packageName, null))
            try {
                activity.startActivity(intent)
                invoke.resolve()
            } catch (e: Exception) {
                invoke.reject(e.message ?: "Could not open settings")
            }
        }
    }

    override fun onPause() {
        disableReader()
        adView?.pause()
        super.onPause()
    }

    override fun onResume() {
        super.onResume()
        enableReader()
        trigger("resumed", JSObject())
        if (bannerBox?.visibility == View.VISIBLE) adView?.resume()
    }

    override fun onDestroy() {
        adView?.destroy()
        super.onDestroy()
    }
}
