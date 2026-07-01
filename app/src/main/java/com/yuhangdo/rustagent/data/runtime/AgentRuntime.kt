package com.yuhangdo.rustagent.data.runtime

import com.yuhangdo.rustagent.model.ChatMessage
import com.yuhangdo.rustagent.model.ProviderSettings
import com.yuhangdo.rustagent.model.RunEventType
import com.yuhangdo.rustagent.model.ToolApproval
import com.yuhangdo.rustagent.model.ToolApprovalDecision
import com.yuhangdo.rustagent.model.ToolApprovalScope
import com.yuhangdo.rustagent.model.ToolResultPresentation
import kotlinx.coroutines.flow.Flow

data class AgentRuntimeRequest(
    val runId: String,
    val sessionId: String,
    val triggerLabel: String,
    val history: List<ChatMessage>,
    val settings: ProviderSettings,
)

sealed interface AgentRuntimeEvent {
    data class RunUpdate(
        val type: RunEventType,
        val details: String,
        val title: String = type.displayName,
    ) : AgentRuntimeEvent

    data class OutputUpdate(
        val reasoningContent: String,
        val answerContent: String,
    ) : AgentRuntimeEvent

    data class ApprovalRequested(val approval: ToolApproval) : AgentRuntimeEvent
    data class ToolResult(val result: ToolResultPresentation) : AgentRuntimeEvent
}

interface AgentRuntime {
    fun execute(request: AgentRuntimeRequest): Flow<AgentRuntimeEvent>

    suspend fun cancel(runId: String) = Unit

    suspend fun resolveApproval(
        runId: String,
        approvalId: String,
        decision: ToolApprovalDecision,
        scope: ToolApprovalScope,
    ) = Unit

    suspend fun readArtifact(runId: String, artifactId: String): String = ""
}

fun interface AgentRuntimeResolver {
    fun resolve(settings: ProviderSettings): AgentRuntime
}
