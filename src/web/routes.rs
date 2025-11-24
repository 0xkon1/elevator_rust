use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio::time::{interval, Duration};
use tower_http::services::ServeDir;
use log::{info, error};

use crate::simulation::controller::SimulationState;
use crate::simulation::types::{ElevatorRequest, Floor, Direction};

/// The shared state for the web server, allowing access to the simulation state
/// and the ability to send floor requests to the controller.
#[derive(Clone)]
struct AppState {
    simulation_state: Arc<Mutex<SimulationState>>,
    floor_request_tx: mpsc::Sender<ElevatorRequest>,
}

/// Starts the Axum web server.
pub async fn start_server(
    simulation_state: Arc<Mutex<SimulationState>>,
    floor_request_tx: mpsc::Sender<ElevatorRequest>,
) {
    let app_state = AppState {
        simulation_state,
        floor_request_tx,
    };

    let app = Router::new()
        // Serve static files from the "static" directory
        .nest_service("/", ServeDir::new("static"))
        .route("/api/health", get(|| async { "OK" }))
        .route("/ws", get(ws_handler))
        .route("/call_elevator", post(call_elevator_handler))
        .with_state(app_state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    info!("Web server listening on http://0.0.0.0:3000");
    axum::serve(listener, app).await.unwrap();
}

/// Handles WebSocket connections for real-time simulation state updates.
async fn ws_handler(
    ws: WebSocketUpgrade,
    State(app_state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(|socket| handle_socket(socket, app_state))
}

/// Sends periodic updates of the simulation state over a WebSocket connection.
async fn handle_socket(mut socket: WebSocket, app_state: AppState) {
    let mut interval = interval(Duration::from_millis(200)); // Update every 200ms

    loop {
        interval.tick().await;

        let json_state = { // New block to limit the scope of sim_state_guard
            let sim_state_guard = app_state.simulation_state.lock().unwrap();
            serde_json::to_string(&*sim_state_guard).unwrap()
        }; // sim_state_guard is dropped here

        if socket.send(Message::Text(json_state)).await.is_err() {
            info!("WebSocket client disconnected.");
            break;
        }
    }
}

/// Represents a request from the web UI to call an elevator.
#[derive(Debug, Deserialize)]
struct CallElevatorPayload {
    floor: Floor,
    direction: Direction,
}

/// Handles incoming elevator call requests from the web UI.
async fn call_elevator_handler(
    State(app_state): State<AppState>,
    Json(payload): Json<CallElevatorPayload>,
) -> impl IntoResponse {
    info!("Received elevator call request: Floor {}, Direction {:?}", payload.floor, payload.direction);

    let request = ElevatorRequest::FloorCall {
        floor: payload.floor,
        direction: payload.direction,
    };

    if let Err(e) = app_state.floor_request_tx.send(request).await {
        error!("Failed to send floor request to controller: {}", e);
        return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to process request").into_response();
    }

    (StatusCode::OK, "Request received").into_response()
}