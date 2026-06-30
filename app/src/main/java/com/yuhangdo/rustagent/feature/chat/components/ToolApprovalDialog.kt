package com.yuhangdo.rustagent.feature.chat.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.yuhangdo.rustagent.model.ToolApproval
import com.yuhangdo.rustagent.model.ToolApprovalDecision
import com.yuhangdo.rustagent.model.ToolApprovalScope

@Composable
fun ToolApprovalDialog(
    approval: ToolApproval,
    onResolve: (ToolApprovalDecision, ToolApprovalScope) -> Unit,
) {
    val target = approval.command
        ?: approval.destination
        ?: approval.paths.joinToString("\n").ifBlank { approval.inputPreview }
    AlertDialog(
        onDismissRequest = { },
        title = { Text("Allow ${approval.toolName}?") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = "Risk class: ${approval.access.replace('_', ' ')}",
                    style = MaterialTheme.typography.labelLarge,
                )
                Text(target, style = MaterialTheme.typography.bodyMedium)
            }
        },
        confirmButton = {
            Column(modifier = Modifier.fillMaxWidth()) {
                TextButton(onClick = { onResolve(ToolApprovalDecision.ALLOW, ToolApprovalScope.ONCE) }) {
                    Text("Allow once")
                }
                TextButton(onClick = { onResolve(ToolApprovalDecision.ALLOW, ToolApprovalScope.SESSION) }) {
                    Text("Allow for session")
                }
                TextButton(onClick = { onResolve(ToolApprovalDecision.ALLOW, ToolApprovalScope.PERSISTED) }) {
                    Text("Always allow this target")
                }
            }
        },
        dismissButton = {
            Column {
                TextButton(onClick = { onResolve(ToolApprovalDecision.DENY, ToolApprovalScope.ONCE) }) {
                    Text("Deny once")
                }
                TextButton(onClick = { onResolve(ToolApprovalDecision.DENY, ToolApprovalScope.PERSISTED) }) {
                    Text("Always deny")
                }
            }
        },
    )
}
