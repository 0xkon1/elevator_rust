use std::collections::BTreeSet;
use std::time::Instant;

// Constants
pub const NUM_ELEVATORS: usize = 3;
pub const NUM_FLOORS: u8 = 4; // 0, 1, 2, 3
pub const MAX_PASSENGERS_PER_ELEVATOR: usize = 2;
pub const DOOR_OPERATION_TIME: u64 = 300; // ms
pub const DOOR_OPEN_TIMEOUT: u64 = 3000; // ms
pub const TRAVEL_TIME_PER_FLOOR: u64 = 1000; // ms
pub const OBSTACLE_DETECTION_CHANCE: f64 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Direction {
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoorState {
    Open,
    Closed,
    Opening,
    Closing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElevatorState {
    Idle,
    Moving,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FloorRequest {
    pub floor: u8,
    pub direction: Direction,
}

#[derive(Debug, Clone)]
pub struct Passenger {
    pub id: u32,
    pub origin: u8,
    pub destination: u8,
}

#[derive(Debug, Clone)]
pub struct Elevator {
    pub id: usize,
    pub current_floor: u8,
    pub state: ElevatorState,
    pub direction: Option<Direction>,
    pub requests: BTreeSet<u8>,
    pub door_state: DoorState,
    pub door_timer: Instant,
    pub passengers: Vec<Passenger>,
}

impl Elevator {
    pub fn new(id: usize) -> Self {
        Elevator {
            id,
            current_floor: 0,
            state: ElevatorState::Idle,
            direction: None,
            requests: BTreeSet::new(),
            door_state: DoorState::Closed,
            door_timer: Instant::now(),
            passengers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SystemState {
    pub elevators: Vec<Elevator>,
    pub floor_requests: Vec<FloorRequest>,
}

impl SystemState {
    pub fn new() -> Self {
        SystemState {
            elevators: (0..NUM_ELEVATORS).map(Elevator::new).collect(),
            floor_requests: Vec::new(),
        }
    }
}
