//! Inference Scheduler

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, Semaphore, mpsc};
use crate::backend::{InferenceRequest, InferenceResponse, StreamToken, LoadedModel};
use crate::error::Result;

#[derive(Debug, Clone)]
pub struct ScheduledRequest {
    pub id: String,
    pub model_name: String,
    pub request: InferenceRequest,
    pub response_tx: mpsc::Sender<InferenceResponse>,
    pub stream_tx: Option<mpsc::Sender<StreamToken>>,
    pub priority: Priority,
    pub submitted_at: Instant,
    pub deadline: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Low = 0,
    Normal = 1,
    High = 2,
    Critical = 3,
}

pub struct InferenceScheduler {
    max_concurrent: usize,
    semaphore: Arc<Semaphore>,
    queues: [Mutex<VecDeque<ScheduledRequest>>; 4],
    stats: Arc<Mutex<SchedulerStats>>,
}

#[derive(Debug, Default)]
struct SchedulerStats {
    total_requests: u64,
    completed_requests: u64,
    failed_requests: u64,
    avg_queue_time_ms: f64,
    avg_execution_time_ms: f64,
}

impl InferenceScheduler {
    pub fn new(max_concurrent: usize) -> Self {
        Self {
            max_concurrent,
            semaphore: Arc::new(Semaphore::new(max_concurrent)),
            queues: [
                Mutex::new(VecDeque::new()),  // Low
                Mutex::new(VecDeque::new()),  // Normal
                Mutex::new(VecDeque::new()),  // High
                Mutex::new(VecDeque::new()),  // Critical
            ],
            stats: Arc::new(Mutex::new(SchedulerStats::default())),
        }
    }

    pub async fn schedule(&self, request: ScheduledRequest) -> Result<()> {
        let priority_idx = request.priority as usize;
        let mut queue = self.queues[priority_idx].lock().await;
        queue.push_back(request);

        // Try to process
        self.process_queues().await;
        Ok(())
    }

    async fn process_queues(&self) {
        // Try to acquire permit
        let permit = match self.semaphore.try_acquire() {
            Ok(p) => p,
            Err(_) => return,  // No capacity
        };

        // Find highest priority request
        for i in (0..4).rev() {
            let mut queue = self.queues[i].lock().await;
            if let Some(req) = queue.pop_front() {
                drop(queue);
                drop(permit);  // We'll re-acquire in execute

                let scheduler = self.clone();
                let req_clone = req.clone();
                tokio::spawn(async move {
                    let _permit = scheduler.semaphore.acquire().await.unwrap();
                    scheduler.execute(req_clone).await;
                });
                return;
            }
        }
    }

    async fn execute(&self, req: ScheduledRequest) {
        let queue_time = req.submitted_at.elapsed().as_millis() as f64;
        let exec_start = Instant::now();

        // Get model (would come from registry)
        // For now, simulate
        let result = self.execute_inference(&req).await;

        let exec_time = exec_start.elapsed().as_millis() as f64;

        // Update stats
        let mut stats = self.stats.lock().await;
        stats.total_requests += 1;
        if result.is_ok() {
            stats.completed_requests += 1;
        } else {
            stats.failed_requests += 1;
        }
        stats.avg_queue_time_ms = (stats.avg_queue_time_ms * (stats.total_requests - 1) as f64 + queue_time) / stats.total_requests as f64;
        stats.avg_execution_time_ms = (stats.avg_execution_time_ms * (stats.total_requests - 1) as f64 + exec_time) / stats.total_requests as f64;

        // Send response
        let _ = req.response_tx.send(result.unwrap_or_else(|e| InferenceResponse {
            id: req.id,
            tokens: vec![],
            usage: crate::backend::TokenUsage::default(),
            finish_reason: crate::backend::FinishReason::Error(e.to_string()),
        })).await;

        // Process next
        self.process_queues().await;
    }

    async fn execute_inference(&self, req: &ScheduledRequest) -> Result<InferenceResponse> {
        // This would call the actual model
        // For now, return a placeholder
        Ok(InferenceResponse {
            id: req.id.clone(),
            tokens: vec!["[scheduler execution placeholder]".to_string()],
            usage: crate::backend::TokenUsage::default(),
            finish_reason: crate::backend::FinishReason::Stop,
        })
    }

    pub async fn stats(&self) -> SchedulerStats {
        self.stats.lock().await.clone()
    }

    pub fn max_concurrent(&self) -> usize {
        self.max_concurrent
    }

    pub async fn pending_count(&self) -> usize {
        let mut total = 0;
        for i in 0..4 {
            total += self.queues[i].lock().await.len();
        }
        total
    }
}

impl Clone for InferenceScheduler {
    fn clone(&self) -> Self {
        Self {
            max_concurrent: self.max_concurrent,
            semaphore: self.semaphore.clone(),
            queues: [
                Mutex::new(VecDeque::new()),
                Mutex::new(VecDeque::new()),
                Mutex::new(VecDeque::new()),
                Mutex::new(VecDeque::new()),
            ],
            stats: self.stats.clone(),
        }
    }
}