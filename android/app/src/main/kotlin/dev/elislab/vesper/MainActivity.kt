package dev.elislab.vesper

import android.Manifest
import android.annotation.SuppressLint
import android.app.TimePickerDialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.res.AssetManager
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.text.format.DateFormat
import android.util.Log
import android.view.Gravity
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.addCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.edit
import androidx.core.graphics.ColorUtils
import androidx.core.graphics.Insets
import androidx.core.graphics.toColorInt
import androidx.core.net.toUri
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.isVisible
import androidx.core.view.updatePadding
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.WebMessageCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import java.io.IOException
import java.net.HttpURLConnection
import java.nio.ByteBuffer
import java.util.concurrent.Executors
import org.json.JSONException
import org.json.JSONObject

/**
 * Where the bundled page lives. Everything the reader writes is stored under
 * this address, so it must never change.
 */
private const val HOME = "https://appassets.androidplatform.net"
private const val PAPER = "paper"

/** Where `Layout::of` in src/ui/kit.rs stops being a phone's. */
private const val WIDE_LAYOUT = 720

/** Only what the page itself needs; other sites are reached through the bridge. */
private const val POLICY = "default-src 'self' data: blob:; script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'; " +
    "style-src 'self' 'unsafe-inline'; object-src 'none'; frame-src 'none'; form-action 'none'"

/** Shows the web build that is bundled in the app, and does for it what a page cannot. */
class MainActivity : ComponentActivity() {
    private val saved by lazy { getSharedPreferences("vesper", MODE_PRIVATE) }
    private val background = Executors.newFixedThreadPool(4)
    private val texts by lazy { Texts(filesDir.resolve("texts"), Hosts(this, saved)::allows) }
    private lateinit var root: LinearLayout
    private lateinit var offer: UpdateOffer
    private lateinit var updates: Updates
    private var page: WebView? = null

    /** Room at the top and bottom of the page that system bars cover. */
    private var pageInsets = Insets.NONE

    /** What a tapped notification opens, until the page is there to be told. */
    private var toOpen: String? = null
    private var pageReady = false

    /** Waiting for the reader to allow notifications or not. */
    private val asking = mutableListOf<() -> Unit>()
    private val permission = registerForActivityResult(ActivityResultContracts.RequestPermission()) {
        asking.toList().also { asking.clear() }.forEach { it() }
    }

    // Registers with Android, which has to happen before the app has started.
    private val outgoing = Outgoing(this, background)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        WindowCompat.enableEdgeToEdge(window)
        if (Build.VERSION.SDK_INT >= 29) window.isNavigationBarContrastEnforced = false

        root = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        offer = UpdateOffer(this)
        setContentView(root)
        paint(saved.getInt(PAPER, getColor(R.color.paper_dark)))

        if (!canRun()) {
            askForNewerWebView()
            return
        }
        page = createPage().also { root.addView(it, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f)) }
        root.addView(offer, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        ViewCompat.setOnApplyWindowInsetsListener(root) { _, insets ->
            fit(insets)
            WindowInsetsCompat.CONSUMED
        }
        offer.addOnLayoutChangeListener { _, _, top, _, bottom, _, oldTop, _, oldBottom ->
            if (bottom - top != oldBottom - oldTop) root.post { root.requestApplyInsets() }
        }
        onBackPressedDispatcher.addCallback(this) { goBack() }
        updates = Updates(this, saved, background, offer)
        // Neither turning the page back on nor the list of recent apps is a tap.
        val again = intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        if (savedInstanceState == null && !again) toOpen = intent.getStringExtra(OPEN)
        page?.loadUrl("$HOME/")
    }

    override fun onResume() {
        super.onResume()
        page?.onResume()
        if (page != null) {
            updates.returned()
            updates.look()
        }
        Reminders.inFront = true
        tell("vesperAttend(true)")
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        toOpen = intent.getStringExtra(OPEN) ?: return
        openPlace()
    }

    override fun onPause() {
        Reminders.inFront = false
        tell("vesperAttend(false)")
        page?.onPause()
        super.onPause()
    }

    override fun onStop() {
        super.onStop()
        if (page != null) updates.left()
    }

    override fun onDestroy() {
        page?.destroy()
        background.shutdownNow()
        super.onDestroy()
    }

    // ----------------------------------------------------------- The page

    private fun canRun() = WebViewCompat.getCurrentWebViewPackage(this) != null && listOf(
        WebViewFeature.WEB_MESSAGE_LISTENER,
        WebViewFeature.WEB_MESSAGE_ARRAY_BUFFER,
        WebViewFeature.DOCUMENT_START_SCRIPT,
    ).all(WebViewFeature::isFeatureSupported)

    @SuppressLint("SetJavaScriptEnabled", "RequiresFeature")
    private fun createPage() = WebView(this).apply {
        setBackgroundColor(saved.getInt(PAPER, getColor(R.color.paper_dark)))
        overScrollMode = WebView.OVER_SCROLL_NEVER
        isVerticalScrollBarEnabled = false
        isHorizontalScrollBarEnabled = false
        // Vesper answers a long press itself. Android would select the page,
        // with handles, a menu and a buzz.
        isHapticFeedbackEnabled = false
        setOnLongClickListener { true }
        settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            textZoom = 100
            setGeolocationEnabled(false)
            setSupportZoom(false)
        }
        WebView.setWebContentsDebuggingEnabled(BuildConfig.DEBUG)
        webViewClient = Client()
        // Neither exists on any other page, should one ever be shown here.
        WebViewCompat.addWebMessageListener(this, "vesperNative", setOf(HOME), ::answer)
        WebViewCompat.addDocumentStartJavaScript(
            this, assets.open("bridge.js").use { it.readBytes().decodeToString() }, setOf(HOME),
        )
    }

    private inner class Client : WebViewClient() {
        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
            val url = request.url
            // Nothing else is ever loaded into the page.
            return if (url.scheme == "https" && url.host == HOME.toUri().host) bundled(url.path.orEmpty()) else missing()
        }

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            val url = request.url
            if (url.toString().startsWith("$HOME/")) return false
            openOutside(url)
            return true
        }

        override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
            pageReady = false
        }

        override fun onPageFinished(view: WebView, url: String) = tellInsets()

        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            Log.w("Vesper", "the page ended, starting it again")
            root.removeView(view)
            page = null
            view.destroy()
            recreate()
            return true
        }
    }

    private fun bundled(path: String): WebResourceResponse {
        val name = path.trim('/').ifEmpty { "index.html" }
        val type = when (name.substringAfterLast('.')) {
            "html" -> "text/html"
            "js" -> "text/javascript"
            "wasm" -> "application/wasm"
            "svg" -> "image/svg+xml"
            "png" -> "image/png"
            "webp" -> "image/webp"
            "ttf" -> "font/ttf"
            else -> return missing()
        }
        return try {
            WebResourceResponse(
                type, if (type.startsWith("text/")) "utf-8" else null, 200, "OK",
                mapOf("Content-Security-Policy" to POLICY, "X-Content-Type-Options" to "nosniff"),
                assets.open("web/$name", AssetManager.ACCESS_STREAMING),
            )
        } catch (_: IOException) {
            missing()
        }
    }

    private fun missing() = WebResourceResponse("text/plain", "utf-8", 404, "Not Found", emptyMap(), ByteArray(0).inputStream())

    private fun openOutside(url: Uri) {
        if (url.scheme !in setOf("https", "http", "mailto")) return
        try {
            startActivity(Intent(Intent.ACTION_VIEW, url).addCategory(Intent.CATEGORY_BROWSABLE))
        } catch (error: ActivityNotFoundException) {
            Log.i("Vesper", "nothing opens $url", error)
        }
    }

    private fun goBack() {
        val leave = { moveTaskToBack(true) }
        page?.evaluateJavascript("typeof vesperBack === 'function' && vesperBack()") { if (it != "true") leave() }
            ?: leave()
    }

    private fun tell(call: String) {
        if (pageReady) page?.evaluateJavascript(call, null)
    }

    private fun openPlace() {
        if (!pageReady) return
        tell("vesperOpen(${JSONObject.quote(toOpen ?: return)})")
        toOpen = null
    }

    // --------------------------------------------------------- The bridge

    private fun packed(id: Int, document: Document): ByteArray = ByteBuffer.allocate(8 + document.body.size)
        .putInt(id).putInt(document.status).put(document.body).array()

    /** Answers `assets/bridge.js`, which describes the messages. */
    @SuppressLint("RequiresFeature")
    private fun answer(view: WebView, message: WebMessageCompat, origin: Uri, isMainFrame: Boolean, reply: JavaScriptReplyProxy) {
        if (!isMainFrame || origin.toString() != HOME) return
        if (message.type == WebMessageCompat.TYPE_ARRAY_BUFFER) {
            outgoing.take(message.arrayBuffer) { id, answer -> if (page === view) reply.postMessage(packed(id, answer)) }
            return
        }
        val question = try {
            JSONObject(message.data ?: return)
        } catch (_: JSONException) {
            return
        }
        if (question.has("paper")) {
            keepPaper(question.optString("paper"))
            return
        }
        val id = question.optInt("id")
        fun give(document: Document) {
            if (page === view) reply.postMessage(packed(id, document))
        }
        fun give(text: String) = give(Document(HttpURLConnection.HTTP_OK, text.toByteArray()))
        when {
            question.has("ready") -> {
                pageReady = true
                openPlace()
                return
            }
            question.has("reminders") -> return Reminders.take(this, question.optString("reminders"))
            question.has("notificationSettings") -> return openNotificationSettings()
            question.has("notifications") -> {
                val answer = { give(Reminders.access(this)) }
                if (question.optBoolean("notifications")) askForNotifications(answer) else answer()
                return
            }
            question.has("update") -> return updates.lookNow { give(it) }
            question.has("time") -> return pickTime(question.optInt("time")) { give(it?.toString().orEmpty()) }
        }
        background.execute {
            val document = try {
                when {
                    question.has("get") -> texts.get(question.getString("get"))
                    question.has("forget") -> {
                        texts.forget()
                        Document(HttpURLConnection.HTTP_OK, ByteArray(0))
                    }
                    else -> Document(0, ByteArray(0))
                }
            } catch (error: Exception) {
                Log.i("Vesper", "no answer to $question", error)
                Document(0, ByteArray(0))
            }
            runOnUiThread { give(document) }
        }
    }

    // ----------------------------------------------------------- Reminders

    /** Android shows its question twice at most, and after that just says no. */
    private fun askForNotifications(then: () -> Unit) {
        if (Build.VERSION.SDK_INT < 33 || NotificationManagerCompat.from(this).areNotificationsEnabled()) return then()
        asking += then
        if (asking.size == 1) permission.launch(Manifest.permission.POST_NOTIFICATIONS)
    }

    private fun openNotificationSettings() {
        val settings = Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
        try {
            startActivity(settings)
        } catch (error: ActivityNotFoundException) {
            Log.w("Vesper", "no settings for notifications", error)
        }
    }

    private fun pickTime(minutes: Int, then: (Int?) -> Unit) {
        var chosen: Int? = null
        val theme = if (isDark(saved.getInt(PAPER, getColor(R.color.paper_dark)))) R.style.Vesper_Clock_Dark else R.style.Vesper_Clock_Light
        TimePickerDialog(
            this, theme, { _, hour, minute -> chosen = hour * 60 + minute },
            minutes / 60, minutes % 60, DateFormat.is24HourFormat(this),
        ).apply {
            setOnDismissListener { then(chosen) }
            show()
        }
    }

    // ------------------------------------------------------ Around the page

    private fun keepPaper(name: String) {
        val color = try {
            name.toColorInt()
        } catch (_: IllegalArgumentException) {
            return
        }
        saved.edit { putInt(PAPER, color) }
        paint(color)
        // Android shows this one before Vesper runs, from the next start on.
        if (Build.VERSION.SDK_INT >= 31) {
            splashScreen.setSplashScreenTheme(if (isDark(color)) R.style.Vesper_Dark else R.style.Vesper_Light)
        }
    }

    private fun isDark(color: Int) = ColorUtils.calculateLuminance(color) < 0.5

    private fun paint(color: Int) {
        root.setBackgroundColor(color)
        page?.setBackgroundColor(color)
        offer.paint(isDark(color))
        WindowCompat.getInsetsController(window, root).run {
            isAppearanceLightStatusBars = !isDark(color)
            isAppearanceLightNavigationBars = !isDark(color)
        }
    }

    /**
     * On a phone the page reaches under the bars at the top and bottom and is
     * told how high they are. The keyboard, cutouts at the sides and the update
     * offer take their room away from it instead, and so does every bar where
     * there is room for Vesper's wide layout, which is made for windows.
     */
    private fun fit(insets: WindowInsetsCompat) {
        val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
        val keyboard = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
        val offered = offer.isVisible
        val width = resources.displayMetrics.run { (widthPixels - bars.left - bars.right) / density }
        val wide = width >= WIDE_LAYOUT
        root.setPadding(bars.left, if (wide) bars.top else 0, bars.right, if (wide) maxOf(keyboard, bars.bottom) else keyboard)
        offer.updatePadding(bottom = if (wide || keyboard > 0) 0 else bars.bottom)
        pageInsets = when {
            wide -> Insets.NONE
            keyboard > 0 || offered -> Insets.of(0, bars.top, 0, 0)
            else -> Insets.of(0, bars.top, 0, bars.bottom)
        }
        tellInsets()
    }

    private fun tellInsets() {
        val density = resources.displayMetrics.density
        page?.evaluateJavascript(
            "document.documentElement.style.setProperty('--inset-top', '${pageInsets.top / density}px');" +
                "document.documentElement.style.setProperty('--inset-bottom', '${pageInsets.bottom / density}px')",
            null,
        )
    }

    private fun askForNewerWebView() {
        val margin = (24 * resources.displayMetrics.density).toInt()
        val dark = isDark(saved.getInt(PAPER, getColor(R.color.paper_dark)))
        root.gravity = Gravity.CENTER
        root.setPadding(margin, margin, margin, margin)
        root.addView(TextView(this).apply {
            setText(R.string.webview_outdated)
            setTextColor(if (dark) Color.WHITE else Color.BLACK)
            textSize = 17f
        })
        root.addView(Button(this).apply {
            setText(R.string.open_play_store)
            setOnClickListener { openOutside("https://play.google.com/store/apps/details?id=com.google.android.webview".toUri()) }
        }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = margin })
    }
}
