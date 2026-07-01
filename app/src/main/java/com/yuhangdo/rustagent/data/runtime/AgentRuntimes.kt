package com.yuhangdo.rustagent.data.runtime

import android.app.Application
import com.yuhangdo.rustagent.model.ChatMessage
import com.yuhangdo.rustagent.model.FakeProviderScenario
import com.yuhangdo.rustagent.model.MessageRole
import com.yuhangdo.rustagent.model.ProviderSettings
import com.yuhangdo.rustagent.model.ProviderType
import com.yuhangdo.rustagent.model.RunEventType
import com.yuhangdo.rustagent.model.ToolApproval
import com.yuhangdo.rustagent.model.ToolApprovalDecision
import com.yuhangdo.rustagent.model.ToolApprovalScope
import com.yuhangdo.rustagent.model.ToolArtifactPresentation
import com.yuhangdo.rustagent.model.ToolResultPresentation
import com.yuhangdo.rustagent.model.summarizeReasoning
import com.yuhangdo.rustagent.runtime.NativeRustRuntimeBridge
import com.yuhangdo.rustagent.runtime.RustEmbeddedRuntimeBridge
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException

class AgentRuntimeFactory(
    application: Application,
    private val okHttpClient: OkHttpClient,
    private val nativeRustRuntimeBridge: NativeRustRuntimeBridge = RustEmbeddedRuntimeBridge,
) : AgentRuntimeResolver {
    private val fakeRuntime = FakeAgentRuntime()
    private val embeddedRustAgentRuntime = EmbeddedRustAgentRuntime(
        okHttpClient = okHttpClient,
        nativeRustRuntimeBridge = nativeRustRuntimeBridge,
        appStorageDir = application.applicationContext.filesDir.absolutePath,
    )

    override fun resolve(settings: ProviderSettings): AgentRuntime = when (runtimeRouteFor(settings.providerType)) {
        RuntimeRoute.FAKE -> fakeRuntime
        RuntimeRoute.EMBEDDED_RUST -> embeddedRustAgentRuntime
    }
}

internal enum class RuntimeRoute { FAKE, EMBEDDED_RUST }

internal fun runtimeRouteFor(providerType: ProviderType): RuntimeRoute = when (providerType) {
    ProviderType.FAKE -> RuntimeRoute.FAKE
    else -> RuntimeRoute.EMBEDDED_RUST
}

class FakeAgentRuntime : AgentRuntime {
    override fun execute(request: AgentRuntimeRequest): Flow<AgentRuntimeEvent> = flow {
        emit(AgentRuntimeEvent.RunUpdate(RunEventType.STARTED, request.triggerLabel))
        emit(
            AgentRuntimeEvent.RunUpdate(
                RunEventType.REQUEST_BUILT,
                "Built prompt context from ${request.history.size} transcript messages.",
            ),
        )
        emit(
            AgentRuntimeEvent.RunUpdate(
                RunEventType.PROVIDER_SELECTED,
                "${request.settings.providerType.displayName} | ${request.settings.model}",
            ),
        )

        val latestPrompt = request.history.lastOrNull { it.role == MessageRole.USER }?.answerContent.orEmpty()
        when (request.settings.fakeScenario) {
            FakeProviderScenario.SUCCESS_WITH_REASONING -> {
                val reasoning = buildString {
                    append("Routing request through the fake runtime. ")
                    append("This run includes reasoning and answer output for embedded-console validation. ")
                    if (latestPrompt.isNotBlank()) {
                        append("Latest prompt: ")
                        append(latestPrompt.take(64))
                        append(".")
                    }
                }
                val answer = buildString {
                    append("Fake runtime completed successfully. ")
                    append("Use this mode to verify the run timeline and final answer rendering. ")
                    if (latestPrompt.isNotBlank()) {
                        append("Prompt summary: ")
                        append(latestPrompt.take(96))
                    }
                }
                emit(AgentRuntimeEvent.OutputUpdate(reasoningContent = reasoning, answerContent = ""))
                emit(AgentRuntimeEvent.RunUpdate(RunEventType.REASONING_SUMMARY, summarizeReasoning(reasoning, 400)))
                delay(180)
                emit(AgentRuntimeEvent.OutputUpdate(reasoningContent = reasoning, answerContent = answer))
                emit(AgentRuntimeEvent.RunUpdate(RunEventType.ANSWER_RECEIVED, answer.take(400)))
                emit(AgentRuntimeEvent.RunUpdate(RunEventType.COMPLETED, "Completed in 180ms."))
            }

            FakeProviderScenario.SUCCESS_ANSWER_ONLY -> {
                val answer = buildString {
                    append("Fake runtime returned a final answer without reasoning output. ")
                    if (latestPrompt.isNotBlank()) {
                        append("Prompt summary: ")
                        append(latestPrompt.take(96))
                    }
                }
                emit(AgentRuntimeEvent.OutputUpdate(reasoningContent = "", answerContent = answer))
                emit(AgentRuntimeEvent.RunUpdate(RunEventType.ANSWER_RECEIVED, answer.take(400)))
                emit(AgentRuntimeEvent.RunUpdate(RunEventType.COMPLETED, "Completed immediately."))
            }

            FakeProviderScenario.EMPTY_RESPONSE -> {
                val answer = "Provider returned an empty answer body."
                delay(120)
                emit(AgentRuntimeEvent.OutputUpdate(reasoningContent = "", answerContent = answer))
                emit(AgentRuntimeEvent.RunUpdate(RunEventType.ANSWER_RECEIVED, answer))
                emit(AgentRuntimeEvent.RunUpdate(RunEventType.COMPLETED, "Completed with an empty-response placeholder."))
            }

            FakeProviderScenario.DELAYED_SUCCESS -> {
                val reasoning = "Fake runtime is intentionally delayed. This helps validate long-running run states."
                emit(AgentRuntimeEvent.OutputUpdate(reasoningContent = reasoning, answerContent = ""))
                emit(AgentRuntimeEvent.RunUpdate(RunEventType.REASONING_SUMMARY, reasoning))
                delay(1_300)
                val answer = "Delayed fake runtime completed successfully after a synthetic wait."
                emit(AgentRuntimeEvent.OutputUpdate(reasoningContent = reasoning, answerContent = answer))
                emit(AgentRuntimeEvent.RunUpdate(RunEventType.ANSWER_RECEIVED, answer))
                emit(AgentRuntimeEvent.RunUpdate(RunEventType.COMPLETED, "Completed after an artificial delay."))
            }

            FakeProviderScenario.PROVIDER_ERROR -> {
                delay(100)
                emit(AgentRuntimeEvent.RunUpdate(RunEventType.FAILED, "Synthetic fake-runtime failure for console diagnostics."))
            }
        }
    }
}

class EmbeddedRustAgentRuntime(
    private val okHttpClient: OkHttpClient,
    private val nativeRustRuntimeBridge: NativeRustRuntimeBridge,
    private val appStorageDir: String,
) : AgentRuntime {
    override fun execute(request: AgentRuntimeRequest): Flow<AgentRuntimeEvent> = flow {
        emit(AgentRuntimeEvent.RunUpdate(RunEventType.STARTED, request.triggerLabel))
        emit(
            AgentRuntimeEvent.RunUpdate(
                RunEventType.REQUEST_BUILT,
                "Built prompt context from ${request.history.size} transcript messages.",
            ),
        )
        emit(
            AgentRuntimeEvent.RunUpdate(
                RunEventType.PROVIDER_SELECTED,
                "${request.settings.providerType.displayName} | ${request.settings.model}",
            ),
        )

        try {
            val port = nativeRustRuntimeBridge.ensureServerStarted(appStorageDir)
            val baseUrl = "http://127.0.0.1:$port/api"
            awaitBridgeReady(baseUrl)
            val startResponse = postJson(
                url = "$baseUrl/runs",
                payload = request.toJson(),
            )
            startResponse.use { response ->
                if (!response.isSuccessful) {
                    throw IOException("Embedded runtime HTTP ${response.code}: ${response.body?.string().orEmpty().take(300)}")
                }
            }

            var deliveredEventCount = 0
            val deliveredApprovalIds = mutableSetOf<String>()
            val deliveredToolResultIds = mutableSetOf<String>()
            var lastReasoning = ""
            var lastAnswer = ""

            while (true) {
                delay(250)
                val snapshotResponse = getJson("$baseUrl/runs/${request.runId}")
                val snapshotBody = snapshotResponse.use { response ->
                    if (!response.isSuccessful) {
                        throw IOException("Snapshot HTTP ${response.code}: ${response.body?.string().orEmpty().take(300)}")
                    }
                    response.body?.string().orEmpty()
                }
                val snapshot = RuntimeRunSnapshot.fromJson(snapshotBody)

                snapshot.events.drop(deliveredEventCount).forEach { event ->
                    emit(
                        AgentRuntimeEvent.RunUpdate(
                            type = event.type,
                            title = event.title,
                            details = event.details,
                        ),
                    )
                }
                deliveredEventCount = snapshot.events.size

                snapshot.pendingApprovals
                    .filter { it.decision.isNullOrBlank() && deliveredApprovalIds.add(it.approvalId) }
                    .forEach { approval ->
                        emit(AgentRuntimeEvent.ApprovalRequested(approval.toDomain()))
                    }
                snapshot.toolResults
                    .filter { deliveredToolResultIds.add(it.toolCallId) }
                    .forEach { result -> emit(AgentRuntimeEvent.ToolResult(result)) }

                if (snapshot.reasoningContent != lastReasoning || snapshot.answerContent != lastAnswer) {
                    lastReasoning = snapshot.reasoningContent
                    lastAnswer = snapshot.answerContent
                    emit(
                        AgentRuntimeEvent.OutputUpdate(
                            reasoningContent = snapshot.reasoningContent,
                            answerContent = snapshot.answerContent,
                        ),
                    )
                }

                when (snapshot.status) {
                    "COMPLETED", "FAILED", "CANCELLED" -> break
                }
            }
        } catch (throwable: Throwable) {
            emit(
                AgentRuntimeEvent.RunUpdate(
                    RunEventType.FAILED,
                    throwable.readableSummary("Unknown embedded runtime error."),
                ),
            )
        }
    }.flowOn(Dispatchers.IO)

    override suspend fun cancel(runId: String) {
        val port = nativeRustRuntimeBridge.ensureServerStarted(appStorageDir)
        val baseUrl = "http://127.0.0.1:$port/api"
        awaitBridgeReady(baseUrl)
        okHttpClient.newCall(
            Request.Builder()
                .url("$baseUrl/runs/$runId/cancel")
                .post("{}".toRequestBody("application/json; charset=utf-8".toMediaType()))
                .build(),
        ).execute().use { response ->
            if (!response.isSuccessful) {
                throw IOException("Cancel HTTP ${response.code}: ${response.body?.string().orEmpty().take(300)}")
            }
        }
    }

    override suspend fun resolveApproval(
        runId: String,
        approvalId: String,
        decision: ToolApprovalDecision,
        scope: ToolApprovalScope,
    ) {
        val port = nativeRustRuntimeBridge.ensureServerStarted(appStorageDir)
        val baseUrl = "http://127.0.0.1:$port/api"
        awaitBridgeReady(baseUrl)
        postJson(
            url = "$baseUrl/runs/$runId/approvals/$approvalId",
            payload = JSONObject().apply {
                put("decision", decision.apiValue)
                put("scope", scope.apiValue)
            },
        ).use { response ->
            if (!response.isSuccessful) {
                throw IOException("Approval HTTP ${response.code}: ${response.body?.string().orEmpty().take(300)}")
            }
        }
    }

    override suspend fun readArtifact(runId: String, artifactId: String): String {
        val port = nativeRustRuntimeBridge.ensureServerStarted(appStorageDir)
        val baseUrl = "http://127.0.0.1:$port/api"
        awaitBridgeReady(baseUrl)
        return getJson("$baseUrl/runs/$runId/artifacts/$artifactId").use { response ->
            if (!response.isSuccessful) {
                throw IOException("Artifact HTTP ${response.code}: ${response.body?.string().orEmpty().take(300)}")
            }
            JSONObject(response.body?.string().orEmpty()).optString("content")
        }
    }

    private fun AgentRuntimeRequest.toJson(): JSONObject = JSONObject().apply {
        put("runId", runId)
        put("sessionId", sessionId)
        put("triggerLabel", triggerLabel)
        put("history", JSONArray().apply {
            history.forEach { message ->
                put(
                    JSONObject().apply {
                        put("role", message.role.apiValue)
                        put("content", message.asProviderContent())
                    },
                )
            }
        })
        put(
            "settings",
            JSONObject().apply {
                put("baseUrl", settings.effectiveBaseUrl())
                put("apiKey", settings.apiKey)
                put("model", settings.model)
                put("systemPrompt", settings.systemPrompt)
                put(
                    "mcpServers",
                    runCatching { JSONArray(settings.mcpServersJson) }.getOrElse { JSONArray() },
                )
            },
        )
        put(
            "workspaceRoot",
            settings.workspaceRoot.ifBlank { appStorageDir },
        )
    }

    private fun postJson(url: String, payload: JSONObject) = okHttpClient.newCall(
        Request.Builder()
            .url(url)
            .header("Content-Type", "application/json")
            .post(payload.toString().toRequestBody("application/json; charset=utf-8".toMediaType()))
            .build(),
    ).execute()

    private fun getJson(url: String) = okHttpClient.newCall(
        Request.Builder()
            .url(url)
            .get()
            .build(),
    ).execute()

    private suspend fun awaitBridgeReady(baseUrl: String) {
        var lastFailure: Throwable? = null
        repeat(12) { attempt ->
            try {
                getJson("$baseUrl/health").use { response ->
                    if (response.isSuccessful) {
                        return
                    }
                    lastFailure = IOException("Bridge health HTTP ${response.code}")
                }
            } catch (throwable: Throwable) {
                lastFailure = throwable
            }

            delay(if (attempt < 3) 75 else 150)
        }

        throw IOException(
            lastFailure?.readableSummary("Embedded runtime bridge did not become ready.")
                ?: "Embedded runtime bridge did not become ready.",
            lastFailure,
        )
    }
}

private data class RuntimeRunSnapshot(
    val runId: String,
    val sessionId: String,
    val status: String,
    val activeModel: String,
    val reasoningContent: String,
    val answerContent: String,
    val totalTokens: Int,
    val totalCostUsd: Double,
    val budgetState: RuntimeBudgetState,
    val modelUsage: RuntimeSessionUsageTotals,
    val events: List<RuntimeRunEvent>,
    val pendingApprovals: List<RuntimeToolApproval>,
    val toolResults: List<ToolResultPresentation>,
) {
    companion object {
        fun fromJson(raw: String): RuntimeRunSnapshot {
            val json = JSONObject(raw)
            val runId = json.optString("runId")
            val eventsArray = json.optJSONArray("events") ?: JSONArray()
            val events = buildList {
                for (index in 0 until eventsArray.length()) {
                    val eventJson = eventsArray.optJSONObject(index) ?: continue
                    val eventType = eventJson.optString("eventType").toRunEventType()
                    add(
                        RuntimeRunEvent(
                            type = eventType,
                            title = eventJson.optString("title").ifBlank { eventType.displayName },
                            details = eventJson.optString("details"),
                        ),
                    )
                }
            }
            val approvalsArray = json.optJSONArray("pendingApprovals") ?: JSONArray()
            val pendingApprovals = buildList {
                for (index in 0 until approvalsArray.length()) {
                    val approval = approvalsArray.optJSONObject(index) ?: continue
                    add(RuntimeToolApproval.fromJson(approval))
                }
            }
            val toolResultsArray = json.optJSONArray("toolResults") ?: JSONArray()
            val toolResults = buildList {
                for (index in 0 until toolResultsArray.length()) {
                    val result = toolResultsArray.optJSONObject(index) ?: continue
                    val artifactsArray = result.optJSONArray("artifacts") ?: JSONArray()
                    val artifacts = buildList {
                        for (artifactIndex in 0 until artifactsArray.length()) {
                            val artifact = artifactsArray.optJSONObject(artifactIndex) ?: continue
                            add(
                                ToolArtifactPresentation(
                                    artifactId = artifact.optString("artifactId"),
                                    byteSize = artifact.optLong("byteSize"),
                                    sha256 = artifact.optString("sha256"),
                                    mediaType = artifact.optString("mediaType"),
                                ),
                            )
                        }
                    }
                    add(
                        ToolResultPresentation(
                            runId = runId,
                            toolCallId = result.optString("toolCallId"),
                            toolName = result.optString("toolName"),
                            outputPreview = result.optString("outputPreview"),
                            renderKind = result.optString("renderKind"),
                            artifacts = artifacts,
                        ),
                    )
                }
            }
            return RuntimeRunSnapshot(
                runId = runId,
                sessionId = json.optString("sessionId"),
                status = json.optString("status"),
                activeModel = json.optString("activeModel"),
                reasoningContent = json.optString("reasoningContent"),
                answerContent = json.optString("answerContent"),
                totalTokens = json.optInt("totalTokens"),
                totalCostUsd = json.optDouble("totalCostUsd"),
                budgetState = RuntimeBudgetState.fromJson(json.optJSONObject("budgetState")),
                modelUsage = RuntimeSessionUsageTotals.fromJson(json.optJSONObject("modelUsage")),
                events = events,
                pendingApprovals = pendingApprovals,
                toolResults = toolResults,
            )
        }
    }
}

private data class RuntimeToolApproval(
    val approvalId: String,
    val runId: String,
    val toolCallId: String,
    val toolName: String,
    val access: String,
    val paths: List<String>,
    val command: String?,
    val destination: String?,
    val inputPreview: String,
    val decision: String?,
) {
    fun toDomain(): ToolApproval = ToolApproval(
        approvalId = approvalId,
        runId = runId,
        toolCallId = toolCallId,
        toolName = toolName,
        access = access,
        paths = paths,
        command = command,
        destination = destination,
        inputPreview = inputPreview,
    )

    companion object {
        fun fromJson(json: JSONObject): RuntimeToolApproval {
            val pathsJson = json.optJSONArray("paths") ?: JSONArray()
            val paths = buildList {
                for (index in 0 until pathsJson.length()) add(pathsJson.optString(index))
            }
            return RuntimeToolApproval(
                approvalId = json.optString("approvalId"),
                runId = json.optString("runId"),
                toolCallId = json.optString("toolCallId"),
                toolName = json.optString("toolName"),
                access = json.optString("access"),
                paths = paths,
                command = json.optionalString("command"),
                destination = json.optionalString("destination"),
                inputPreview = json.opt("input")?.toString().orEmpty(),
                decision = json.optionalString("decision"),
            )
        }
    }
}

private data class RuntimeBudgetState(
    val softBudgetUsd: Double?,
    val hardBudgetUsd: Double?,
    val warningEmitted: Boolean,
    val hardLimitReached: Boolean,
    val totalCostUsd: Double,
) {
    companion object {
        fun fromJson(json: JSONObject?): RuntimeBudgetState = RuntimeBudgetState(
            softBudgetUsd = json.optionalDouble("soft_budget_usd"),
            hardBudgetUsd = json.optionalDouble("hard_budget_usd"),
            warningEmitted = json?.optBoolean("warning_emitted") == true,
            hardLimitReached = json?.optBoolean("hard_limit_reached") == true,
            totalCostUsd = json?.optDouble("total_cost_usd") ?: 0.0,
        )
    }
}

private data class RuntimeSessionUsageTotals(
    val totalTokens: Int,
    val totalCostUsd: Double,
    val modelUsage: Map<String, RuntimeModelUsage>,
) {
    companion object {
        fun fromJson(json: JSONObject?): RuntimeSessionUsageTotals {
            val modelUsageJson = json?.optJSONObject("model_usage")
            val modelUsage = buildMap {
                if (modelUsageJson != null) {
                    val keys = modelUsageJson.keys()
                    while (keys.hasNext()) {
                        val key = keys.next()
                        put(key, RuntimeModelUsage.fromJson(modelUsageJson.optJSONObject(key)))
                    }
                }
            }

            return RuntimeSessionUsageTotals(
                totalTokens = json?.optInt("total_tokens") ?: 0,
                totalCostUsd = json?.optDouble("total_cost_usd") ?: 0.0,
                modelUsage = modelUsage,
            )
        }
    }
}

private data class RuntimeModelUsage(
    val promptTokens: Int,
    val completionTokens: Int,
    val totalTokens: Int,
    val totalCostUsd: Double,
    val callCount: Int,
) {
    companion object {
        fun fromJson(json: JSONObject?): RuntimeModelUsage = RuntimeModelUsage(
            promptTokens = json?.optInt("prompt_tokens") ?: 0,
            completionTokens = json?.optInt("completion_tokens") ?: 0,
            totalTokens = json?.optInt("total_tokens") ?: 0,
            totalCostUsd = json?.optDouble("total_cost_usd") ?: 0.0,
            callCount = json?.optInt("call_count") ?: 0,
        )
    }
}

private data class RuntimeRunEvent(
    val type: RunEventType,
    val title: String,
    val details: String,
)

private fun Throwable.readableSummary(fallback: String): String {
    val className = this::class.java.simpleName.ifBlank { "RuntimeError" }
    val detail = message?.trim().orEmpty()
    return if (detail.isBlank()) {
        "$fallback ($className)"
    } else {
        "$className: $detail"
    }
}

private fun String.toRunEventType(): RunEventType = when (this) {
    "TOOL_APPROVAL_REQUESTED" -> RunEventType.APPROVAL_REQUIRED
    "TOOL_APPROVAL_RESOLVED" -> RunEventType.APPROVAL_RESOLVED
    else -> RunEventType.entries.firstOrNull { it.name == this } ?: RunEventType.FAILED
}

private val MessageRole.apiValue: String
    get() = when (this) {
        MessageRole.USER -> "user"
        MessageRole.ASSISTANT -> "assistant"
        MessageRole.SYSTEM -> "system"
    }

private fun ChatMessage.asProviderContent(): String = answerContent.trim()

private fun JSONObject?.optionalDouble(key: String): Double? {
    if (this == null || isNull(key)) {
        return null
    }
    return optDouble(key)
}

private fun JSONObject.optionalString(key: String): String? {
    if (isNull(key)) return null
    return optString(key).takeIf { it.isNotBlank() }
}

private fun ProviderSettings.effectiveBaseUrl(): String = baseUrl.ifBlank {
    when (providerType) {
        ProviderType.OPENROUTER -> "https://openrouter.ai/api/v1"
        ProviderType.GEMINI_COMPATIBLE -> "https://generativelanguage.googleapis.com/v1beta/openai"
        ProviderType.ANTHROPIC_NATIVE, ProviderType.EMBEDDED_RUST_AGENT -> "https://api.anthropic.com"
        ProviderType.OPENAI_COMPATIBLE, ProviderType.FAKE -> baseUrl
    }
}
