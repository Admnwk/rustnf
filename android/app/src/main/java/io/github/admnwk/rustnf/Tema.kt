// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.RowScope
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

// Cor propria (azul-petroleo), a mesma do icone; sem a cor dinamica do Android 12+, para o app ter cara propria.
// Os `surfaceContainer` sao o fundo com 5, 8 e 11% da cor principal: quem nao os define leva o lilas padrao do Material
// (o fundo dos dialogos e' o `High`). O `Highest` e' o `surfaceVariant`.
private val Claro = lightColorScheme(
    primary = Color(0xFF006879),
    onPrimary = Color(0xFFFFFFFF),
    primaryContainer = Color(0xFFA9EDFF),
    onPrimaryContainer = Color(0xFF001F26),
    secondary = Color(0xFF4B6268),
    onSecondary = Color(0xFFFFFFFF),
    secondaryContainer = Color(0xFFCEE7EE),
    onSecondaryContainer = Color(0xFF061F24),
    tertiary = Color(0xFF1E6B45),
    onTertiary = Color(0xFFFFFFFF),
    tertiaryContainer = Color(0xFFA6F3C2),
    onTertiaryContainer = Color(0xFF002111),
    background = Color(0xFFF5FAFC),
    onBackground = Color(0xFF171D1E),
    surface = Color(0xFFF5FAFC),
    onSurface = Color(0xFF171D1E),
    surfaceVariant = Color(0xFFDBE4E7),
    onSurfaceVariant = Color(0xFF3F484B),
    outline = Color(0xFF6F797B),
    surfaceContainerLowest = Color(0xFFFFFFFF),
    surfaceContainerLow = Color(0xFFE9F3F5),
    surfaceContainer = Color(0xFFE1EEF2),
    surfaceContainerHigh = Color(0xFFDAEAEE),
    surfaceContainerHighest = Color(0xFFDBE4E7),
)

private val Escuro = darkColorScheme(
    primary = Color(0xFF54D7F3),
    onPrimary = Color(0xFF003640),
    primaryContainer = Color(0xFF004E5C),
    onPrimaryContainer = Color(0xFFA9EDFF),
    secondary = Color(0xFFB2CBD2),
    onSecondary = Color(0xFF1D3439),
    secondaryContainer = Color(0xFF334A50),
    onSecondaryContainer = Color(0xFFCEE7EE),
    tertiary = Color(0xFF8BD7A7),
    onTertiary = Color(0xFF00391F),
    tertiaryContainer = Color(0xFF005230),
    onTertiaryContainer = Color(0xFFA6F3C2),
    background = Color(0xFF0F1416),
    onBackground = Color(0xFFDEE3E5),
    surface = Color(0xFF0F1416),
    onSurface = Color(0xFFDEE3E5),
    surfaceVariant = Color(0xFF3F484B),
    onSurfaceVariant = Color(0xFFBFC8CB),
    outline = Color(0xFF899295),
    surfaceContainerLowest = Color(0xFF0A0F10),
    surfaceContainerLow = Color(0xFF121E21),
    surfaceContainer = Color(0xFF152428),
    surfaceContainerHigh = Color(0xFF17292E),
    surfaceContainerHighest = Color(0xFF3F484B),
)

@Composable
fun TemaRustnf(conteudo: @Composable () -> Unit) {
    MaterialTheme(colorScheme = if (isSystemInDarkTheme()) Escuro else Claro, content = conteudo)
}

/** O botao contornado com a cor do app: o do Material passou a escrever em cinza, com a borda apagada. */
@Composable
internal fun BotaoContornado(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    content: @Composable RowScope.() -> Unit,
) {
    val cores = MaterialTheme.colorScheme
    OutlinedButton(
        onClick = onClick,
        modifier = modifier,
        enabled = enabled,
        colors = ButtonDefaults.outlinedButtonColors(
            contentColor = cores.primary,
            disabledContentColor = cores.onSurface.copy(alpha = 0.38f),
        ),
        border = BorderStroke(1.dp, if (enabled) cores.outline else cores.onSurface.copy(alpha = 0.12f)),
        content = content,
    )
}

/** O botao so' de texto (o dos dialogos) com a cor do app, pelo mesmo motivo. */
@Composable
internal fun BotaoDeTexto(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    content: @Composable RowScope.() -> Unit,
) {
    val cores = MaterialTheme.colorScheme
    TextButton(
        onClick = onClick,
        modifier = modifier,
        enabled = enabled,
        colors = ButtonDefaults.textButtonColors(
            contentColor = cores.primary,
            disabledContentColor = cores.onSurface.copy(alpha = 0.38f),
        ),
        content = content,
    )
}
