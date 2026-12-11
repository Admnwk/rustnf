package io.github.admnwk.rustnf

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import uniffi.rustnf_ffi.cnpjValido
import uniffi.rustnf_ffi.opensslVersao
import uniffi.rustnf_ffi.versao

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            MaterialTheme {
                Surface(modifier = Modifier.fillMaxSize()) {
                    Tela()
                }
            }
        }
    }
}

@androidx.compose.runtime.Composable
private fun Tela() {
    var cnpj by remember { mutableStateOf("") }
    Column(
        modifier = Modifier.fillMaxSize().safeDrawingPadding().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("rustnf ${versao()}", style = MaterialTheme.typography.headlineSmall)
        Text(opensslVersao(), style = MaterialTheme.typography.bodyMedium)
        OutlinedTextField(
            value = cnpj,
            onValueChange = { cnpj = it.filter { c -> c.isLetterOrDigit() }.uppercase().take(14) },
            label = { Text("CNPJ") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        if (cnpj.length == 14) {
            Text(if (cnpjValido(cnpj)) "CNPJ valido" else "CNPJ com digito errado")
        }
    }
}
