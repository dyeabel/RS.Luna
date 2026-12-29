package io.github.dyeabel.jarvis

import android.annotation.SuppressLint
import android.app.Activity
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.widget.RemoteViews

/**
 * Otevře aplikaci a rovnou poslouchá. Je neviditelná a není přístupná jiným aplikacím, takže
 * nahrávání nemůže spustit nikdo cizí.
 */
class MluvitActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        MainActivity.mluvitHned = true
        startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        finish()
    }
}

private fun mluvit(kde: Context) =
    Intent(kde, MluvitActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

private fun mluvitZvenku(kde: Context): PendingIntent =
    PendingIntent.getActivity(kde, 1, mluvit(kde), PendingIntent.FLAG_IMMUTABLE)

/** Dlaždice v rychlém nastavení nad oznámeními. */
class Dlazdice : TileService() {
    override fun onStartListening() {
        qsTile?.run {
            state = Tile.STATE_INACTIVE
            label = slozVetu(Veta(R.string.mluvit))
            updateTile()
        }
    }

    @SuppressLint("StartActivityAndCollapseDeprecated") // Novější cesta je až od Androidu 14.
    override fun onClick() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startActivityAndCollapse(mluvitZvenku(this))
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(mluvit(this))
        }
    }
}

/** Tlačítko na plochu. */
class Widget : AppWidgetProvider() {
    override fun onUpdate(kde: Context, spravce: AppWidgetManager, ktere: IntArray) {
        val vzhled = RemoteViews(kde.packageName, R.layout.widget)
        vzhled.setContentDescription(R.id.widget, kde.slozVetu(Veta(R.string.mluvit_popis)))
        vzhled.setOnClickPendingIntent(R.id.widget, mluvitZvenku(kde))
        spravce.updateAppWidget(ktere, vzhled)
    }

    companion object {
        /**
         * Popis tlačítka pro čtečku obrazovky podle právě zvoleného jazyka.
         * shortcut: změnu jazyka celého telefonu pozná až příští překreslení, hlídat ji, až to bude vadit.
         */
        fun prekresli(kde: Context) {
            val spravce = AppWidgetManager.getInstance(kde) ?: return
            Widget().onUpdate(kde, spravce, spravce.getAppWidgetIds(ComponentName(kde, Widget::class.java)))
        }
    }
}
