package dev.elislab.vesper

import android.content.Context
import android.graphics.Typeface
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import android.widget.TextView
import androidx.annotation.StringRes
import androidx.core.graphics.toColorInt

/** A line under the page: "Vesper 1.2.3 is available", with Later and Update. */
class UpdateOffer(context: Context) : LinearLayout(context) {
    private val message = text().apply { layoutParams = LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f) }
    private val later = button(R.string.later)
    private val update = button(R.string.update).apply { typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL) }

    init {
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(52)
        visibility = GONE
        addView(message)
        addView(later)
        addView(update)
    }

    fun show(title: String, onUpdate: () -> Unit, onLater: () -> Unit) {
        message.text = title
        update.setOnClickListener { onUpdate() }
        later.setOnClickListener { onLater() }
        later.visibility = VISIBLE
        update.visibility = VISIBLE
        visibility = VISIBLE
    }

    /** Says something else and leaves the buttons. */
    fun retitle(title: String) {
        message.text = title
    }

    /** Says something while nothing can be chosen. */
    fun say(title: String) {
        message.text = title
        later.visibility = GONE
        update.visibility = GONE
    }

    fun hide() {
        visibility = GONE
    }

    fun paint(dark: Boolean) {
        setBackgroundColor((if (dark) "#201C19" else "#E9DFCF").toColorInt())
        message.setTextColor((if (dark) "#ECE4D6" else "#201B16").toColorInt())
        later.setTextColor((if (dark) "#A59A8A" else "#6B6052").toColorInt())
        update.setTextColor((if (dark) "#E07A74" else "#8F2424").toColorInt())
    }

    private fun text() = TextView(context).apply {
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
        setPadding(dp(16), dp(8), dp(16), dp(8))
    }

    private fun button(@StringRes label: Int) = text().apply {
        setText(label)
        gravity = Gravity.CENTER
        minHeight = dp(48)
        isClickable = true
        isFocusable = true
        val ripple = TypedValue()
        context.theme.resolveAttribute(android.R.attr.selectableItemBackground, ripple, true)
        setBackgroundResource(ripple.resourceId)
        accessibilityDelegate = object : View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: android.view.accessibility.AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = "android.widget.Button"
            }
        }
    }

    private fun dp(value: Int) = (value * resources.displayMetrics.density).toInt()
}
