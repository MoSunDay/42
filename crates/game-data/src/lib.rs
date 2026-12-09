//! Strongly-typed static configuration tables and startup redline validators for 《仙盟问道》.
//!
//! 100% `wasm32-unknown-unknown` compatible: embeds all 9 canonical TOML tables via `include_str!`
//! while also supporting dynamic override loading for modding/testing.

pub mod schema;
pub mod validate;

pub use schema::*;
pub use validate::{validate_game_data, DataValidationError};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum GameDataError {
    #[error("TOML parse error in {file}: {source}")]
    Toml {
        file: &'static str,
        #[source]
        source: toml::de::Error,
    },
    #[error("Game data invariant validation failed ({count} errors): {errors:?}", count = .0.len(), errors = .0)]
    Validation(Vec<DataValidationError>),
}

/// Raw TOML text bundle for all 9 game configuration tables.
#[derive(Debug, Clone, Copy)]
pub struct TomlBundle<'a> {
    pub classes: &'a str,
    pub equipment: &'a str,
    pub gems: &'a str,
    pub enlightenment: &'a str,
    pub artifacts: &'a str,
    pub maps: &'a str,
    pub activities: &'a str,
    pub pets: &'a str,
    pub medicines: &'a str,
    pub economy: &'a str,
}

impl TomlBundle<'static> {
    pub const fn embedded() -> Self {
        Self {
            classes: include_str!("../data/classes.toml"),
            equipment: include_str!("../data/equipment.toml"),
            gems: include_str!("../data/gems.toml"),
            enlightenment: include_str!("../data/enlightenment.toml"),
            artifacts: include_str!("../data/artifacts.toml"),
            maps: include_str!("../data/maps.toml"),
            activities: include_str!("../data/activities.toml"),
            pets: include_str!("../data/pets.toml"),
            medicines: include_str!("../data/medicines.toml"),
            economy: include_str!("../data/economy_model.toml"),
        }
    }
}

/// Complete, validated, strongly-typed static game configuration database.
#[derive(Debug, Clone)]
pub struct GameData {
    pub classes: ClassesConfig,
    pub equipment: EquipmentConfig,
    pub gems: GemsConfig,
    pub enlightenment: EnlightenmentConfig,
    pub artifacts: ArtifactsConfig,
    pub maps: MapsConfig,
    pub activities: ActivitiesConfig,
    pub pets: PetsConfig,
    pub medicines: MedicinesConfig,
    pub economy: EconomyConfig,
}

impl GameData {
    /// Load and strictly validate the embedded canonical configuration tables.
    pub fn load_embedded() -> Result<Self, GameDataError> {
        Self::load_from_bundle(TomlBundle::embedded())
    }

    /// Parse all 9 tables from TOML strings and enforce all startup redline invariants.
    pub fn load_from_bundle(bundle: TomlBundle<'_>) -> Result<Self, GameDataError> {
        let data = Self::parse_unchecked(bundle)?;
        validate_game_data(&data).map_err(GameDataError::Validation)?;
        Ok(data)
    }

    /// Parse without running invariant checks (useful for negative validation unit tests).
    pub fn parse_unchecked(bundle: TomlBundle<'_>) -> Result<Self, GameDataError> {
        let classes: ClassesConfig =
            toml::from_str(bundle.classes).map_err(|source| GameDataError::Toml { file: "classes.toml", source })?;
        let equipment: EquipmentConfig =
            toml::from_str(bundle.equipment).map_err(|source| GameDataError::Toml { file: "equipment.toml", source })?;
        let gems: GemsConfig =
            toml::from_str(bundle.gems).map_err(|source| GameDataError::Toml { file: "gems.toml", source })?;
        let enlightenment: EnlightenmentConfig = toml::from_str(bundle.enlightenment)
            .map_err(|source| GameDataError::Toml { file: "enlightenment.toml", source })?;
        let artifacts: ArtifactsConfig =
            toml::from_str(bundle.artifacts).map_err(|source| GameDataError::Toml { file: "artifacts.toml", source })?;
        let maps: MapsConfig =
            toml::from_str(bundle.maps).map_err(|source| GameDataError::Toml { file: "maps.toml", source })?;
        let activities: ActivitiesConfig =
            toml::from_str(bundle.activities).map_err(|source| GameDataError::Toml { file: "activities.toml", source })?;
        let pets: PetsConfig =
            toml::from_str(bundle.pets).map_err(|source| GameDataError::Toml { file: "pets.toml", source })?;
        let medicines: MedicinesConfig =
            toml::from_str(bundle.medicines).map_err(|source| GameDataError::Toml { file: "medicines.toml", source })?;
        let economy: EconomyConfig = toml::from_str(bundle.economy)
            .map_err(|source| GameDataError::Toml { file: "economy_model.toml", source })?;

        Ok(Self {
            classes,
            equipment,
            gems,
            enlightenment,
            artifacts,
            maps,
            activities,
            pets,
            medicines,
            economy,
        })
    }

    pub fn class(&self, id: ClassId) -> Option<&ClassSpec> {
        self.classes.classes.iter().find(|c| c.id == id)
    }

    pub fn skill(&self, id: &str) -> Option<&SkillSpec> {
        self.classes
            .classes
            .iter()
            .flat_map(|c| c.skills.iter())
            .find(|s| s.id == id)
    }

    pub fn artifact(&self, id: &str) -> Option<&ArtifactSpec> {
        self.artifacts.artifacts.iter().find(|a| a.id == id)
    }

    pub fn map(&self, id: &str) -> Option<&MapSpec> {
        self.maps.maps.iter().find(|m| m.id == id)
    }

    pub fn activity(&self, id: &str) -> Option<&ActivitySpec> {
        self.activities.activities.iter().find(|a| a.id == id)
    }

    pub fn pet(&self, id: &str) -> Option<&PetArchetypeSpec> {
        self.pets.archetypes.iter().find(|p| p.id == id)
    }

    pub fn medicine(&self, id: &str) -> Option<&MedicineSpec> {
        self.medicines.medicines.iter().find(|m| m.id == id)
    }
}
