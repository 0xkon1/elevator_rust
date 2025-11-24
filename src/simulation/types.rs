//! Defines the core data structures and enums for the elevator simulation.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Represents the unique identifier for an elevator.
pub type ElevatorId = u32;
/// Represents a floor number in the building.
pub type Floor = u8;
/// Represents the unique identifier for a passenger.
pub type PassengerId = u32;

/// Total number of elevators in the simulation. (F1)
pub const NUM_ELEVATORS: u32 = 3;
/// Total number of floors in the building (0-3). (F1)
pub const NUM_FLOORS: u8 = 4; // Floors 0, 1, 2, 3
/// Maximum number of passengers an elevator can transport. (S5)
pub const MAX_PASSENGERS_PER_ELEVATOR: usize = 2;

/// Represents the direction an elevator or passenger request can take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Direction {
    Up,
    Down,
    None, // For requests that don't specify a direction yet, or stopped elevators
}

/// Represents the state of an elevator's doors. (Z2)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DoorState {
    Closed,
    Opening,
    Open,
    Closing,
}

/// Represents the operational state of an elevator cabin. (Z1)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ElevatorState {
    Stopped, // Cabin stands in level x (Z1)
    Moving,  // Cabin moves from level x to level y (Z1)
    Holding, // Cabin holds in level x (Z1) - e.g., doors are open
}

/// Represents the state of a passenger. (Z3)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PassengerState {
    /// Idle on level x
    Idle { current_floor: Floor, direction: Option<Direction> },
    /// Entering a cabin
    EnteringElevator { id: ElevatorId },
    /// In a cabin
    InElevator { id: ElevatorId, destination_floor: Floor },
    /// Exiting a cabin
    ExitingElevator,
    /// Arrived at destination
    Arrived,
}

impl Default for PassengerState {
    fn default() -> Self {
        PassengerState::Idle {
            current_floor: 0,
            direction: None,
        }
    }
}

/// Represents a request made by a passenger or from a floor. (F3, F3.1, F3.2)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ElevatorRequest {
    /// Request from a floor for an elevator going in a specific direction.
    FloorCall { floor: Floor, direction: Direction },
    /// Request from inside an elevator to go to a specific destination floor.
    CabinCall { floor: Floor },
}

/// Represents the current status of an elevator.
/// This struct will be shared with the web interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElevatorStatus {
    pub id: ElevatorId,
    pub current_floor: Floor,
    pub target_floor: Option<Floor>,
    pub direction: Direction,
    pub door_state: DoorState,
    pub state: ElevatorState, // Added this field
    pub current_passengers: BTreeSet<PassengerId>,
    pub max_passengers: usize,
    pub cabin_calls: BTreeSet<Floor>, // Requests made from inside the cabin
}

impl Default for ElevatorStatus {
    fn default() -> Self {
        ElevatorStatus {
            id: 0,
            current_floor: 0,
            target_floor: None,
            direction: Direction::None,
            door_state: DoorState::Closed,
            state: ElevatorState::Stopped, // Default state
            current_passengers: BTreeSet::new(),
            max_passengers: MAX_PASSENGERS_PER_ELEVATOR,
            cabin_calls: BTreeSet::new(),
        }
    }
}

/// Represents the current status of a passenger for the web interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PassengerStatus {
    pub id: PassengerId,
    pub current_floor: Floor,
    pub destination_floor: Floor,
    pub state: PassengerState,
    pub assigned_elevator_id: Option<ElevatorId>,
}

/// Represents a passenger in the simulation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passenger {
    pub id: PassengerId,
    pub current_floor: Floor,
    pub destination_floor: Floor,
    pub state: PassengerState,
    pub assigned_elevator_id: Option<ElevatorId>,
}

impl Passenger {
    pub fn new(id: PassengerId, current_floor: Floor, destination_floor: Floor) -> Self {
        let direction = if destination_floor > current_floor {
            Some(Direction::Up)
        } else if destination_floor < current_floor {
            Some(Direction::Down)
        } else {
            None // Same floor, no immediate direction needed for external request
        };

        Passenger {
            id,
            current_floor,
            destination_floor,
            state: PassengerState::Idle {
                current_floor,
                direction,
            },
            assigned_elevator_id: None,
        }
    }
}
