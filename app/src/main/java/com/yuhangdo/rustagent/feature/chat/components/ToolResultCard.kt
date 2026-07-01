package com.yuhangdo.rustagent.feature.chat.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import com.yuhangdo.rustagent.model.ToolResultPresentation

@Composable
fun ToolResultCard(
    result: ToolResultPresentation,
    onOpenArtifact: (String, String) -> Unit,
) {
    val label = when (result.renderKind) {
        "command" -> "Command"
        "file" -> "File"
        "diff" -> "Diff"
        "search" -> "Search results"
        "agent" -> "Agent"
        "json" -> "Structured result"
        else -> "Tool result"
    }
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text("$label · ${result.toolName}", style = MaterialTheme.typography.labelLarge)
            Text(
                result.outputPreview,
                style = MaterialTheme.typography.bodySmall,
                fontFamily = if (result.renderKind in setOf("command", "diff", "json")) {
                    FontFamily.Monospace
                } else {
                    FontFamily.Default
                },
            )
            result.artifacts.forEach { artifact ->
                Text(
                    "Full output: ${artifact.artifactId} · ${artifact.byteSize} bytes",
                    modifier = Modifier.clickable {
                        onOpenArtifact(result.runId, artifact.artifactId)
                    },
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
        }
    }
}
