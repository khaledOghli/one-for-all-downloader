package dev.oneforall.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

private val light = lightColorScheme(
    primary = Color(0xFFFFC53D), onPrimary = Color(0xFF1D1600), secondary = Color(0xFF14705A), onSecondary = Color.White,
    background = Color(0xFFF2F5F3), onBackground = Color(0xFF10231E), surface = Color(0xFFF2F5F3), onSurface = Color(0xFF10231E),
    surfaceVariant = Color.White, onSurfaceVariant = Color(0xFF536761), surfaceContainerLow = Color.White, surfaceContainerHigh = Color.White,
    surfaceContainer = Color.White, surfaceContainerHighest = Color(0xFFE6ECE8), outline = Color(0xFF7D928A), outlineVariant = Color(0xFFD5DED9), error = Color(0xFFB3301A),
    secondaryContainer = Color(0xFFE2F1EB), onSecondaryContainer = Color(0xFF10231E),
)
private val dark = darkColorScheme(
    primary = Color(0xFFFFC53D), onPrimary = Color(0xFF1D1600), secondary = Color(0xFF5FD0AE), onSecondary = Color(0xFF0C1311),
    background = Color(0xFF0C1311), onBackground = Color(0xFFE9F1ED), surface = Color(0xFF0C1311), onSurface = Color(0xFFE9F1ED),
    surfaceVariant = Color(0xFF141D1A), onSurfaceVariant = Color(0xFF9DB2AA), surfaceContainerLow = Color(0xFF141D1A), surfaceContainerHigh = Color(0xFF1B2723),
    surfaceContainer = Color(0xFF141D1A), surfaceContainerHighest = Color(0xFF0F1815), outline = Color(0xFF5D736A), outlineVariant = Color(0xFF2A3833), error = Color(0xFFFF9A82),
    secondaryContainer = Color(0xFF16302A), onSecondaryContainer = Color(0xFFE9F1ED),
)

@Composable
fun Look(content: @Composable () -> Unit) {
    val t = Typography()
    MaterialTheme(
        colorScheme = if (isSystemInDarkTheme()) dark else light,
        typography = t.copy(titleLarge = t.titleLarge.copy(fontWeight = FontWeight.ExtraBold, letterSpacing = (-0.4).sp), titleMedium = t.titleMedium.copy(fontWeight = FontWeight.Bold)),
        content = content,
    )
}

/** A surface with a hairline around it. */
@Composable
fun Modifier.card(radius: Int = 16): Modifier {
    val shape = RoundedCornerShape(radius.dp)
    return clip(shape).background(MaterialTheme.colorScheme.surfaceVariant).border(1.dp, MaterialTheme.colorScheme.outlineVariant, shape)
}
