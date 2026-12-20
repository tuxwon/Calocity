#include <core/rendering/theme.hpp>
#define NOMINMAX
#include <ShlObj.h>
#include <filesystem>
#include <utilities/memory/memory.hpp>
#include <utilities/addresses/addresses.hpp>
#include <utilities/logging/logging.hpp>
#include <core/systems/systems.hpp>
#include <core/rendering/rendering.hpp>
#include <core/settings.hpp>
#include <core/features/features.hpp>
#include <signatures/game_addresses.hpp>
namespace features::misc {
	namespace detail {
		constexpr std::uint32_t invalid_particle_effect{ static_cast<std::uint32_t>( -1 ) };
	}
	void impacts::on_render_early( xdraw::draw_list& draw_list )
	{
		const auto global_vars = memory::read<std::uintptr_t>( addresses::globals::global_vars );
		const auto current_time = memory::read<float>( global_vars + 0x30 );
		this->render_hit_effect( draw_list, current_time );
		this->render_bullet_impact_overlays( draw_list, current_time );
	}
	void impacts::on_frame_stage_notify( )
	{
		std::unique_lock lock( this->m_mtx );
		if ( this->m_buffered_impact_time > 0.0f )
		{
			this->flush_buffered_impacts( );
			this->m_buffered_impacts.clear( );
			this->m_buffered_impact_time = -1.0f;
		}
	}
	void impacts::on_level_change( )
	{
		std::unique_lock lock( this->m_mtx );
		this->m_hitmarkers.clear( );
		this->m_logs.clear( );
		this->m_pending_hits.clear( );
		this->m_pending_shots.clear( );
		this->m_active_server_shot = this->m_latest_command_shot = 0;
		this->m_bullet_impacts.clear( );
		this->m_buffered_impacts.clear( );
		this->m_buffered_impact_time = -1.0f;
		this->m_hit_effect_time = 0.0f;
		combat::resolver::g_resolver.clear( );
	}
	void impacts::on_render( xdraw::draw_list& draw_list )
	{
		const auto global_vars = memory::read<std::uintptr_t>( addresses::globals::global_vars );
		const auto current_time = memory::read<float>( global_vars + 0x30 );
		{
			std::unique_lock lock( this->m_mtx );
			this->check_misses( );
		}
		this->render_hit_markers( draw_list, current_time );
		this->render_logs( draw_list, current_time );
	}
	void impacts::on_report_hit( std::uintptr_t msg )
	{
		const auto& cfg = settings::g_misc.m_impacts;
		if ( !cfg.hit_marker.value && !cfg.hit_sound.value && !cfg.hit_effect.value )
		{
			return;
		}
		const auto position = memory::read<math::vector3>( msg + 0x18 );
		if ( !std::isfinite( position.x ) || !std::isfinite( position.y ) || !std::isfinite( position.z ) || position.length_sqr( ) < 1.0f )
		{
			return;
		}
		const auto global_vars = memory::read<std::uintptr_t>( addresses::globals::global_vars );
		const auto current_time = memory::read<float>( global_vars + 0x30 );
		std::unique_lock lock( this->m_mtx );
		this->m_pending_hits.push_back( { position, current_time } );
		if ( this->m_pending_hits.size( ) > 10 )
		{
			this->m_pending_hits.erase( this->m_pending_hits.begin( ) );
		}
	}
	void impacts::on_player_hurt( std::uintptr_t event )
	{
		if ( !event )
		{
			return;
		}
		const auto data = this->parse_event( event );
		if ( !data.victim )
		{
			return;
		}
		const auto& cfg = settings::g_misc.m_impacts;
		const auto is_kill = data.health <= 0;
		if ( cfg.hit_marker && data.victim_pawn )
		{
			const auto global_vars = memory::read<std::uintptr_t>( addresses::globals::global_vars );
			const auto current_time = memory::read<float>( global_vars + 0x30 );
			auto position = math::vector3{};
			auto has_position{ false };
			const auto game_scene_node = memory::read<std::uintptr_t>( data.victim_pawn + SCHEMA( "C_BaseEntity", "m_pGameSceneNode"_hash ) );
			if ( game_scene_node )
			{
				const auto origin = memory::read<math::vector3>( game_scene_node + SCHEMA( "CGameSceneNode", "m_vecAbsOrigin"_hash ) );
				const auto view_offset = memory::read<math::vector3>( data.victim_pawn + SCHEMA( "C_BaseModelEntity", "m_vecViewOffset"_hash ) );
				position = origin + view_offset * 0.75f;
				has_position = true;
			}
			std::unique_lock lock( this->m_mtx );
			auto best_idx{ SIZE_MAX };
			auto best_diff{ 0.5f };
			for ( auto i = 0ull; i < this->m_pending_hits.size( ); ++i )
			{
				const auto diff = std::abs( current_time - this->m_pending_hits[ i ].time );
				if ( diff < best_diff )
				{
					best_diff = diff;
					best_idx = i;
				}
			}
			if ( best_idx != SIZE_MAX )
			{
				position = this->m_pending_hits[ best_idx ].position;
				has_position = true;
				this->m_pending_hits.erase( this->m_pending_hits.begin( ) + best_idx );
			}
			else
			{
				for ( auto it = this->m_pending_shots.rbegin( ); it != this->m_pending_shots.rend( ); ++it )
				{
					if ( it->victim_pawn == data.victim_pawn && it->impact_confirmed && current_time - it->impact_time <= 1.0f )
					{
						position = it->impact_position;
						has_position = true;
						break;
					}
				}
			}
			if ( has_position )
			{
				this->m_hitmarkers.push_back( { position, current_time, data.damage } );
				if ( this->m_hitmarkers.size( ) > 10 )
				{
					this->m_hitmarkers.erase( this->m_hitmarkers.begin( ) );
				}
			}
			std::erase_if( this->m_pending_hits, [ & ]( const auto& entry ) { return current_time - entry.time > 0.5f; } );
		}
		if ( is_kill && cfg.death_sound.value )
		{
			this->play_sound( cfg.death_sound_type, cfg.death_sound_volume, cfg.custom_death_sound.value );
		}
		if ( cfg.hit_sound.value )
		{
			this->play_sound( cfg.hit_sound_type, cfg.hit_sound_volume, cfg.custom_hit_sound.value );
		}
		if ( is_kill && cfg.death_effect.value && data.victim_pawn )
		{
			this->play_death_effect( data.victim_pawn );
		}
		if ( cfg.hit_effect.value && data.victim_pawn )
		{
			this->play_hit_effect( data.victim_pawn );
		}
		if ( cfg.hit_log.value )
		{
			this->add_hit_log( data );
		}
	}
	void impacts::on_bullet_impact( std::uintptr_t event )
	{
		if ( !event )
		{
			return;
		}
		const auto userid_key = cstypes::event_hash{ 0, "userid" };
		const auto controller = memory::call<std::uintptr_t>(PATTERN (patterns::game_event_get_controller), event, &userid_key );
		if ( controller != systems::g_local.get( ).controller )
		{
			return;
		}
		const auto x = memory::call<float>(PATTERN (patterns::game_event_get_float), event, "x", 0.0f );
		const auto y = memory::call<float>(PATTERN (patterns::game_event_get_float), event, "y", 0.0f );
		const auto z = memory::call<float>(PATTERN (patterns::game_event_get_float), event, "z", 0.0f );
		{
			std::unique_lock lock( this->m_mtx );
			const auto pos = math::vector3{ x, y, z };
			const auto global_vars = memory::read<std::uintptr_t>( addresses::globals::global_vars );
			const auto current_time = memory::read<float>( global_vars + 0x30 );
			const auto matched = shot_tracking::match_impact(this->m_pending_shots, this->m_active_server_shot, current_time, pos);
			if (matched != shot_tracking::no_match) {
				shot_tracking::record_impact(this->m_pending_shots[matched], pos, current_time);
				this->m_active_server_shot = this->m_pending_shots[matched].id;
			}
			this->check_misses( );
			const auto& cfg = settings::g_misc.m_impacts;
			if ( cfg.bullet_impact_effect.value || cfg.bullet_tracers.value )
			{
				const auto type = cfg.bullet_impact_effect_type.value;
				const auto show_overlay = type == settings::misc::impacts::bullet_impact_type::overlay || type == settings::misc::impacts::bullet_impact_type::both;
				if ( cfg.bullet_tracers.value || show_overlay )
				{
					const auto global_vars = memory::read<std::uintptr_t>( addresses::globals::global_vars );
					const auto current_time = memory::read<float>( global_vars + 0x30 );
					if ( current_time != this->m_buffered_impact_time )
					{
						this->flush_buffered_impacts( );
						this->m_buffered_impact_time = current_time;
						this->m_buffered_impacts.clear( );
						const auto local_pawn = systems::g_local.get( ).pawn;
						if ( local_pawn )
						{
							const auto game_scene_node = memory::read<std::uintptr_t>( local_pawn + SCHEMA( "C_BaseEntity", "m_pGameSceneNode"_hash ) );
							const auto origin = memory::read<math::vector3>( game_scene_node + SCHEMA( "CGameSceneNode", "m_vecAbsOrigin"_hash ) );
							const auto view_offset = memory::read<math::vector3>( local_pawn + SCHEMA( "C_BaseModelEntity", "m_vecViewOffset"_hash ) );
							this->m_buffered_eye_position = origin + view_offset;
						}
					}
					this->m_buffered_impacts.push_back( math::vector3{ x, y, z } );
				}
			}
		}
		const auto& cfg = settings::g_misc.m_impacts;
		if ( cfg.bullet_impact_effect.value )
		{
			const auto type = cfg.bullet_impact_effect_type.value;
			const auto show_sparks = type == settings::misc::impacts::bullet_impact_type::sparks || type == settings::misc::impacts::bullet_impact_type::both;
			if ( show_sparks )
			{
				this->play_bullet_impact_effect( math::vector3{ x, y, z } );
			}
		}
	}
	void impacts::on_get_interpolated_shoot_position( std::uintptr_t weapon_services, float* out )
	{
		const auto local_pawn = systems::g_local.get( ).pawn;
		if ( !local_pawn )
		{
			return;
		}
		const auto local_weapon_services = memory::read<std::uintptr_t>( local_pawn + SCHEMA( "C_BasePlayerPawn", "m_pWeaponServices"_hash ) );
		if ( !local_weapon_services || weapon_services != local_weapon_services )
		{
			return;
		}
		const auto shoot_position = math::vector3{ out[ 0 ], out[ 1 ], out[ 2 ] };
		const auto cmd = systems::g_input.get();
		if (!cmd || !features::combat::nw_rage::finite(shoot_position)) return;
		std::unique_lock lock( this->m_mtx );
		for ( auto& shot : this->m_pending_shots )
		{
			if ( shot.id == this->m_latest_command_shot && shot.command_number == cmd->command_number &&
				!shot.server_confirmed && !shot.resolved && !shot.server_shoot_position_confirmed )
			{
				shot.server_shoot_position = shoot_position;
				shot.server_shoot_position_confirmed = true;
				break;
			}
		}
	}
	void impacts::on_weapon_fire(std::uintptr_t event)
	{
		if (!event) return;
		const auto key = cstypes::event_hash{0, "userid"};
		if (memory::call<std::uintptr_t>(PATTERN(patterns::game_event_get_controller), event, &key) != systems::g_local.get().controller) return;
		const auto globals = memory::read<std::uintptr_t>(addresses::globals::global_vars);
		const auto now = memory::read<float>(globals + 0x30);
		std::unique_lock lock(this->m_mtx);
		const auto index = shot_tracking::match_fire(this->m_pending_shots, now);
		this->m_active_server_shot = 0;
		if (index != shot_tracking::no_match) {
			auto &shot = this->m_pending_shots[index];
			shot.server_confirmed = true; shot.fire_time = now;
			this->m_active_server_shot = shot.id;
		}
	}
	void impacts::on_boom(std::uintptr_t victim_pawn, int hitgroup, float damage, float hitchance, float inaccuracy,
		float spread, const math::vector3& aim_angle, const math::vector3& shoot_position, int tick,
		const std::array<systems::bones::data, 27>& skeleton, const combat::resolver::shot_context& resolver_shot,
		const shot_tracking::geometry& geometry, int command_number)
	{
		const auto globals = memory::read<std::uintptr_t>(addresses::globals::global_vars);
		const auto now = memory::read<float>(globals + 0x30);
		std::unique_lock lock(this->m_mtx);
		const auto duplicate = shot_tracking::match_command(this->m_pending_shots, command_number);
		if (duplicate != shot_tracking::no_match) {
			auto &shot = this->m_pending_shots[duplicate];
			this->m_latest_command_shot = shot.id;
			if (!shot.server_confirmed && !shot.impact_confirmed && !shot.resolved) {
				shot.aim_angle = aim_angle; shot.shoot_position = shoot_position;
				shot.victim_pawn = victim_pawn; shot.hitgroup = hitgroup; shot.damage = damage;
				shot.geometry = geometry; shot.skeleton = skeleton; shot.resolver_shot = resolver_shot;
				shot.hitchance = hitchance; shot.predicted_inaccuracy = inaccuracy; shot.predicted_spread = spread;
				shot.tick = tick; shot.server_shoot_position_confirmed = false;
				const auto owner = memory::read<std::uint32_t>(victim_pawn + SCHEMA("C_BasePlayerPawn", "m_hController"_hash));
				shot.victim_controller = owner ? systems::g_entities.lookup(owner) : 0;
				shot.victim_name = this->get_player_name_from_pawn(victim_pawn);
			}
			return; // Re-editing one command is not another fired bullet.
		}
		shot_record shot{};
		shot.id = ++this->m_next_shot_id; shot.command_number = command_number;
		shot.victim_pawn = victim_pawn;
		const auto handle = memory::read<std::uint32_t>(victim_pawn + SCHEMA("C_BasePlayerPawn", "m_hController"_hash));
		shot.victim_controller = handle ? systems::g_entities.lookup(handle) : 0;
		shot.victim_name = this->get_player_name_from_pawn(victim_pawn);
		shot.hitgroup = hitgroup; shot.damage = damage; shot.hitchance = hitchance;
		shot.predicted_inaccuracy = inaccuracy; shot.predicted_spread = spread;
		shot.aim_angle = aim_angle; shot.shoot_position = shoot_position; shot.tick = tick; shot.time = now;
		shot.skeleton = skeleton; shot.geometry = geometry; shot.resolver_shot = resolver_shot;
		shot.target_velocity = memory::read<math::vector3>(victim_pawn + SCHEMA("C_BaseEntity", "m_vecVelocity"_hash));
		shot.weapon_type = features::combat::g_shared.ctx().weapon_type;
		this->m_latest_command_shot = shot.id;
		this->m_pending_shots.push_back(std::move(shot));
		if (this->m_pending_shots.size() > 64) this->m_pending_shots.erase(this->m_pending_shots.begin());
	}
	const char* impacts::classify_shot_deviation(const shot_record& shot) const
	{
		if (!shot.impact_confirmed) return "no impact data";
		const auto origin = shot.server_shoot_position_confirmed ? shot.server_shoot_position : shot.shoot_position;
		return shot_tracking::deviation(shot.geometry, origin, shot.impact_position, shot.aim_angle,
			shot.predicted_inaccuracy, shot.predicted_spread);
	}
	impacts::hit_data impacts::parse_event( std::uintptr_t event )
	{
		const auto attacker_key = cstypes::event_hash{ 0, "attacker" };
		const auto userid_key = cstypes::event_hash{ 0, "userid" };
		const auto attacker = memory::call<std::uintptr_t>( PATTERN (patterns::game_event_get_controller), event, &attacker_key );
		const auto victim = memory::call<std::uintptr_t>( PATTERN (patterns::game_event_get_controller), event, &userid_key );
		const auto local = systems::g_local.get( );
		if ( !local.controller || !victim || attacker != local.controller || victim == local.controller )
		{
			return {};
		}
		const auto victim_pawn = memory::call<std::uintptr_t>(PATTERN (patterns::game_event_get_pawn), event, &userid_key );
		if (victim_pawn) {
			const auto team = memory::read<int>(victim_pawn + SCHEMA("C_BaseEntity", "m_iTeamNum"_hash));
			if (!local.is_this_other_team(team)) return {};
		}
		const auto damage = memory::call<int>( PATTERN (patterns::game_event_get_int), event, "dmg_health", false );
		const auto hitgroup = memory::call<int>( PATTERN (patterns::game_event_get_int), event, "hitgroup", false );
		auto expected_hitgroup{ 0 };
		auto expected_damage{ 0.0f };
		auto was_aimbot{ false };
		auto weapon_type{ 0u };
		std::string mismatch_reason{};
		{
			const auto globals = memory::read<std::uintptr_t>(addresses::globals::global_vars);
			const auto now = memory::read<float>(globals + 0x30);
			std::unique_lock lock(this->m_mtx);
			const auto index = damage > 0 && hitgroup >= 1 && hitgroup <= 8 ?
				shot_tracking::match_hurt(this->m_pending_shots, this->m_active_server_shot, now, victim_pawn, victim) : shot_tracking::no_match;
			if (index != shot_tracking::no_match) {
				auto &shot = this->m_pending_shots[index];
				expected_hitgroup = shot.hitgroup; expected_damage = shot.damage;
				was_aimbot = true; weapon_type = shot.weapon_type;
				const bool first_hurt = shot_tracking::resolve_hurt(shot, this->m_logs);
				if (first_hurt && (shot.victim_pawn == victim_pawn || shot.victim_controller == victim))
					combat::resolver::g_resolver.feedback(shot.resolver_shot.selection, true);
				if (expected_hitgroup > 0 && hitgroup != expected_hitgroup) mismatch_reason = "hit a different hitgroup";
			} else if (!victim_pawn) return {};
		}
		if ( !was_aimbot )
		{
			if ( local.pawn )
			{
				const auto weapon_services = memory::read<std::uintptr_t>( local.pawn + SCHEMA( "C_BasePlayerPawn", "m_pWeaponServices"_hash ) );
				if ( weapon_services )
				{
					const auto weapon_handle = memory::read<std::uint32_t>( weapon_services + SCHEMA( "CPlayer_WeaponServices", "m_hActiveWeapon"_hash ) );
					const auto weapon = weapon_handle ? systems::g_entities.lookup( weapon_handle ) : 0;
					if ( weapon )
					{
						const auto weapon_vdata = memory::read<std::uintptr_t>( weapon + SCHEMA( "C_BaseEntity", "m_nSubclassID"_hash ) + 0x8 );
						if ( weapon_vdata )
						{
							weapon_type = memory::read<std::uint32_t>( weapon_vdata + SCHEMA( "CCSWeaponBaseVData", "m_WeaponType"_hash ) );
						}
					}
				}
			}
		}
		return
		{
			.victim = victim,
			.victim_pawn = victim_pawn,
			.damage = damage,
			.health = memory::call<int>( PATTERN (patterns::game_event_get_int), event, "health", false ),
			.hitgroup = hitgroup,
			.expected_hitgroup = expected_hitgroup,
			.was_aimbot = was_aimbot,
			.mismatch_reason = std::move( mismatch_reason ),
			.weapon_type = weapon_type,
			.expected_damage = expected_damage
		};
	}
	std::string impacts::get_player_name( std::uintptr_t controller )
	{
		const auto name_ptr = memory::read<std::uintptr_t>( controller + SCHEMA( "CCSPlayerController", "m_sSanitizedPlayerName"_hash ) );
		if ( !name_ptr )
		{
			return "unknown";
		}
		auto name = memory::read_string( name_ptr, 64 );
		std::transform( name.begin( ), name.end( ), name.begin( ), ::tolower );
		return name;
	}
	std::string impacts::get_player_name_from_pawn( std::uintptr_t pawn )
	{
		const auto controller_handle = memory::read<std::uint32_t>( pawn + SCHEMA( "C_BasePlayerPawn", "m_hController"_hash ) );
		if ( !controller_handle )
		{
			return "unknown";
		}
		const auto controller = systems::g_entities.lookup( controller_handle );
		if ( !controller )
		{
			return "unknown";
		}
		return this->get_player_name( controller );
	}
	float impacts::distance_to_nearest_hitbox( const shot_record& shot ) const
	{
		if ( shot.impact_position.length_sqr( ) < 1.0f )
		{
			return -1.0f;
		}
		const auto game_scene_node = memory::read<std::uintptr_t>( shot.victim_pawn + SCHEMA( "C_BaseEntity", "m_pGameSceneNode"_hash ) );
		if ( !game_scene_node )
		{
			return -1.0f;
		}
		const auto hitbox_set = systems::g_hitboxes.query( game_scene_node );
		if ( hitbox_set.count <= 0 )
		{
			return -1.0f;
		}
		auto best_dist{ FLT_MAX };
		for ( const auto& entry : hitbox_set )
		{
			if ( entry.bone < 0 || entry.bone >= static_cast< int >( shot.skeleton.size( ) ) )
			{
				continue;
			}
			const auto& bone = shot.skeleton[ entry.bone ];
			if ( bone.position.length_sqr( ) < 1.0f )
			{
				continue;
			}
			auto dist{ FLT_MAX };
			if ( entry.radius > 0.001f )
			{
				const auto capsule_start = bone.rotation.rotate_vector( entry.mins ) + bone.position;
				const auto capsule_end = bone.rotation.rotate_vector( entry.maxs ) + bone.position;
				const auto segment = capsule_end - capsule_start;
				const auto segment_length_sq = segment.length_sqr( );
				const auto t = segment_length_sq > 0.001f
					? std::clamp( ( shot.impact_position - capsule_start ).dot( segment ) / segment_length_sq, 0.0f, 1.0f )
					: 0.0f;
				dist = ( shot.impact_position - ( capsule_start + segment * t ) ).length( ) - entry.radius;
			}
			else
			{
				auto inverse = bone.rotation;
				inverse.x = -inverse.x;
				inverse.y = -inverse.y;
				inverse.z = -inverse.z;
				const auto local = inverse.rotate_vector( shot.impact_position - bone.position );
				const math::vector3 closest
				{
					std::clamp( local.x, entry.mins.x, entry.maxs.x ),
					std::clamp( local.y, entry.mins.y, entry.maxs.y ),
					std::clamp( local.z, entry.mins.z, entry.maxs.z )
				};
				dist = ( local - closest ).length( );
			}
			if ( dist < best_dist )
			{
				best_dist = dist;
			}
		}
		return best_dist;
	}
	float impacts::ray_distance_to_nearest_hitbox( const shot_record& shot, const math::vector3& direction ) const
	{
		const auto game_scene_node = memory::read<std::uintptr_t>( shot.victim_pawn + SCHEMA( "C_BaseEntity", "m_pGameSceneNode"_hash ) );
		if ( !game_scene_node )
		{
			return FLT_MAX;
		}
		const auto hitbox_set = systems::g_hitboxes.query( game_scene_node );
		if ( hitbox_set.count <= 0 )
		{
			return FLT_MAX;
		}
		auto best_dist{ FLT_MAX };
		const auto shoot_position = shot.server_shoot_position_confirmed ? shot.server_shoot_position : shot.shoot_position;
		for ( const auto& entry : hitbox_set )
		{
			if ( entry.bone < 0 || entry.bone >= static_cast< int >( shot.skeleton.size( ) ) )
			{
				continue;
			}
			const auto& bone = shot.skeleton[ entry.bone ];
			if ( bone.position.length_sqr( ) < 1.0f )
			{
				continue;
			}
			auto dist{ FLT_MAX };
			if ( entry.radius > 0.001f )
			{
				const auto capsule_start = bone.rotation.rotate_vector( entry.mins ) + bone.position;
				const auto capsule_end = bone.rotation.rotate_vector( entry.maxs ) + bone.position;
				const auto segment = capsule_end - capsule_start;
				const auto to_start = capsule_start - shoot_position;
				const auto perpendicular_segment = segment - direction * segment.dot( direction );
				const auto perpendicular_start = to_start - direction * to_start.dot( direction );
				const auto perpendicular_length_sq = perpendicular_segment.length_sqr( );
				auto segment_t = perpendicular_length_sq > 1.0e-6f
					? std::clamp( -perpendicular_start.dot( perpendicular_segment ) / perpendicular_length_sq, 0.0f, 1.0f )
					: 0.0f;
				auto segment_point = capsule_start + segment * segment_t;
				auto ray_t = ( segment_point - shoot_position ).dot( direction );
				if ( ray_t < 0.0f )
				{
					const auto segment_length_sq = segment.length_sqr( );
					segment_t = segment_length_sq > 1.0e-6f
						? std::clamp( ( shoot_position - capsule_start ).dot( segment ) / segment_length_sq, 0.0f, 1.0f )
						: 0.0f;
					segment_point = capsule_start + segment * segment_t;
					ray_t = 0.0f;
				}
				const auto ray_point = shoot_position + direction * ray_t;
				dist = ( segment_point - ray_point ).length( ) - entry.radius;
			}
			else
			{
				auto inverse = bone.rotation;
				inverse.x = -inverse.x;
				inverse.y = -inverse.y;
				inverse.z = -inverse.z;
				const auto local_origin = inverse.rotate_vector( shoot_position - bone.position );
				const auto local_direction = inverse.rotate_vector( direction );
				auto entry_t{ 0.0f };
				auto exit_t{ FLT_MAX };
				const auto intersect_axis = [ & ]( float origin, float delta, float minimum, float maximum )
				{
					if ( std::fabs( delta ) < 1.0e-8f )
					{
						return origin >= minimum && origin <= maximum;
					}
					auto first = ( minimum - origin ) / delta;
					auto second = ( maximum - origin ) / delta;
					if ( first > second ) std::swap( first, second );
					entry_t = std::max( entry_t, first );
					exit_t = std::min( exit_t, second );
					return entry_t <= exit_t;
				};
				if ( intersect_axis( local_origin.x, local_direction.x, entry.mins.x, entry.maxs.x ) &&
					intersect_axis( local_origin.y, local_direction.y, entry.mins.y, entry.maxs.y ) &&
					intersect_axis( local_origin.z, local_direction.z, entry.mins.z, entry.maxs.z ) )
				{
					dist = 0.0f;
				}
				else
				{
					const auto center = ( entry.mins + entry.maxs ) * 0.5f;
					const auto extents = ( entry.maxs - entry.mins ) * 0.5f;
					const auto to_center = center - local_origin;
					const auto projection = std::max( to_center.dot( local_direction ), 0.0f );
					dist = std::max( ( to_center - local_direction * projection ).length( ) - extents.length( ), 0.0f );
				}
			}
			if ( dist < best_dist )
			{
				best_dist = dist;
			}
		}
		return best_dist;
	}
	void impacts::add_hit_log( const hit_data& data )
	{
		const auto global_vars = memory::read<std::uintptr_t>( addresses::globals::global_vars );
		const auto current_time = memory::read<float>( global_vars + 0x30 );
		const auto& cfg = settings::g_misc.m_impacts;
		std::unique_lock lock( this->m_mtx );
		log entry{};
		entry.name = this->get_player_name( data.victim );
		entry.damage = data.damage;
		entry.health = data.health;
		entry.time = current_time;
		entry.offset.set_stiffness( 180.0f );
		entry.offset.set_damping( 16.0f );
		entry.offset.snap( -150.0f );
		entry.offset.set_target( 0.0f );
		entry.alpha.fade_in( 0.15f );
		entry.snapped = false;
		entry.duration = cfg.hit_log_duration;
		entry.hitgroup = systems::g_hitboxes.hitgroup_to_name( data.hitgroup );
		entry.weapon_type = data.weapon_type;
		if ( data.was_aimbot && !data.mismatch_reason.empty( ) )
		{
			const auto expected_name = systems::g_hitboxes.hitgroup_to_name( data.expected_hitgroup );
			entry.reason = std::format( "{} was expected ({})", expected_name, data.mismatch_reason );
		}
		else if ( data.was_aimbot && data.health > 0 && data.expected_damage > 0.0f && static_cast< float >( data.damage ) < data.expected_damage )
		{
			entry.reason = std::format( "expected {:.0f} damage, dealt {}", data.expected_damage, data.damage );
		}
		if ( cfg.hit_log.value )
		{
			this->m_logs.insert( this->m_logs.begin( ), std::move( entry ) );
			if ( this->m_logs.size( ) > 5 )
			{
				this->m_logs.pop_back( );
			}
		}
	}
	void impacts::add_miss_log( const shot_record& shot, const char* reason )
	{
		const auto global_vars = memory::read<std::uintptr_t>( addresses::globals::global_vars );
		const auto current_time = memory::read<float>( global_vars + 0x30 );
		const auto& cfg = settings::g_misc.m_impacts;
		if ( !cfg.miss_log.value )
		{
			return;
		}
		const auto& name = shot.victim_name;
		const auto group = systems::g_hitboxes.hitgroup_to_name( shot.hitgroup );
		log entry{};
		entry.shot_id = shot.id;
		entry.name = name;
		entry.reason = reason;
		entry.damage = 0;
		entry.health = -1;
		entry.time = current_time;
		entry.offset.set_stiffness( 180.0f );
		entry.offset.set_damping( 16.0f );
		entry.offset.snap( -150.0f );
		entry.offset.set_target( 0.0f );
		entry.alpha.fade_in( 0.15f );
		entry.snapped = false;
		entry.is_miss = true;
		entry.duration = settings::g_misc.m_impacts.miss_log_duration;
		entry.weapon_type = shot.weapon_type;
		this->m_logs.insert( this->m_logs.begin( ), std::move( entry ) );
		if ( this->m_logs.size( ) > 5 )
		{
			this->m_logs.pop_back( );
		}
	}
	void impacts::check_misses()
	{
		const auto globals = memory::read<std::uintptr_t>(addresses::globals::global_vars);
		const auto now = memory::read<float>(globals + 0x30);
		for (auto it = this->m_pending_shots.begin(); it != this->m_pending_shots.end();) {
			// Report before expiry as well: a stalled render/frame must not erase
			// an acknowledged miss before the first result check can display it.
			if (shot_tracking::reportable(*it, now)) {
				this->add_miss_log(*it, this->classify_shot_deviation(*it));
				it->miss_reported = true;
			}
			if (!shot_tracking::recent(*it, now)) {
				// Delay resolver miss feedback until the late-hurt retention window ends.
				if (!it->resolved && it->server_confirmed && it->impact_confirmed && it->miss_reported) {
					const auto reason = std::string_view(this->classify_shot_deviation(*it));
					const auto origin = it->server_shoot_position_confirmed ? it->server_shoot_position : it->shoot_position;
					if (reason == "unknown" && combat::resolver::intersects_selected_pose(it->resolver_shot, origin, it->impact_position))
						combat::resolver::g_resolver.feedback(it->resolver_shot.selection, false);
				}
				it = this->m_pending_shots.erase(it); continue;
			}
			++it;
		}
	}
	void impacts::render_hit_markers( xdraw::draw_list& draw_list, float time )
	{
		const auto& cfg = settings::g_misc.m_impacts;
		std::unique_lock lock( this->m_mtx );
		for ( auto it = this->m_hitmarkers.begin( ); it != this->m_hitmarkers.end( ); )
		{
			const auto duration = cfg.hit_marker_duration;
			const auto elapsed = time - it->time;
			if ( elapsed > duration )
			{
				it = this->m_hitmarkers.erase( it );
				continue;
			}
			const auto screen = systems::g_view.project( it->position );
			const auto progress = elapsed / duration;
			const auto ease_out = 1.0f - ( progress * progress );
			const auto alpha = static_cast< std::uint8_t >( ease_out * 255.0f );
			const auto color = xdraw::color( cfg.hit_marker_color.value.r, cfg.hit_marker_color.value.g, cfg.hit_marker_color.value.b, alpha );
			const auto x = screen.x, y = screen.y;
			const auto show_classic = cfg.hit_marker_type == settings::misc::impacts::marker_type::classic || cfg.hit_marker_type == settings::misc::impacts::marker_type::both;
			const auto show_damage = cfg.hit_marker_type == settings::misc::impacts::marker_type::damage || cfg.hit_marker_type == settings::misc::impacts::marker_type::both;
			auto size{ 0.0f };
			auto gap{ 0.0f };
			if ( show_classic )
			{
				const auto expand_progress = std::min( elapsed * 20.0f, 1.0f );
				const auto ease_expand = 1.0f - std::pow( 1.0f - expand_progress, 4.0f );
				const auto base_size{ 10.0f };
				const auto base_gap{ 3.0f };
				const auto expand_amount = 6.0f * ( 1.0f - ease_expand );
				size = base_size + expand_amount;
				gap = base_gap + expand_amount * 0.3f;
			}
			constexpr auto thickness{ 1.25f };
			auto draw_arm = [ & ]( xdraw::draw_list& target, float x1, float y1, float x2, float y2, xdraw::color col, float thick )
				{
					const auto dx = x2 - x1;
					const auto dy = y2 - y1;
					const auto len = std::sqrt( dx * dx + dy * dy );
					if ( len < 0.001f )
					{
						return;
					}
					const auto col_clear = xdraw::color{ col.r, col.g, col.b, 0 };
					const auto mx = ( x1 + x2 ) * 0.5f;
					const auto my = ( y1 + y2 ) * 0.5f;
					const float pts[ ]{ x1, y1, mx, my, x2, y2 };
					const xdraw::color cols[ ]{ col_clear, col, col };
					target.polyline_gradient( pts, cols, false, thick );
				};
			auto damage_text = std::string{};
			auto draw_x{ 0.0f };
			auto draw_y{ 0.0f };
			if ( show_damage )
			{
				const auto base_offset = show_classic ? 20.0f : 0.0f;
				damage_text = std::to_string( it->damage );
				const auto [text_w, text_h] = xdraw::measure_text( damage_text );
				const auto text_x = x - text_w * 0.5f;
				const auto text_y = y - base_offset - text_h * 0.5f;
				const auto shake_progress = std::max( 0.0f, 1.0f - elapsed * 8.0f );
				const auto shake_x = std::sin( elapsed * 50.0f ) * shake_progress * 3.0f;
				const auto shake_y = std::cos( elapsed * 45.0f ) * shake_progress * 2.0f;
				draw_x = text_x + shake_x;
				draw_y = text_y + shake_y;
			}
			if ( cfg.hit_marker_glow && alpha > 0 )
			{
				auto& glow = xdraw::get_glow( );
				const auto glow_a = static_cast< std::uint8_t >( static_cast< float >( alpha ) * cfg.hit_marker_glow_strength );
				const auto glow_col = xdraw::color{ cfg.hit_marker_color.value.r, cfg.hit_marker_color.value.g, cfg.hit_marker_color.value.b, glow_a };
				if ( show_classic )
				{
					for ( auto t = 0; t < 3; ++t )
					{
						const auto glow_thick = thickness + 1.0f + static_cast< float >( t ) * 2.0f;
						draw_arm( glow, x - size, y - size, x - gap, y - gap, glow_col, glow_thick );
						draw_arm( glow, x + size, y - size, x + gap, y - gap, glow_col, glow_thick );
						draw_arm( glow, x - size, y + size, x - gap, y + gap, glow_col, glow_thick );
						draw_arm( glow, x + size, y + size, x + gap, y + gap, glow_col, glow_thick );
					}
				}
				if ( show_damage )
				{
					glow.text( draw_x, draw_y, damage_text, glow_col );
				}
			}
			if ( show_classic )
			{
				draw_arm( draw_list, x - size, y - size, x - gap, y - gap, color, thickness );
				draw_arm( draw_list, x + size, y - size, x + gap, y - gap, color, thickness );
				draw_arm( draw_list, x - size, y + size, x - gap, y + gap, color, thickness );
				draw_arm( draw_list, x + size, y + size, x + gap, y + gap, color, thickness );
			}
			if ( show_damage )
			{
				draw_list.text( draw_x, draw_y, damage_text, color );
			}
			++it;
		}
	}
	void impacts::render_logs( xdraw::draw_list& draw_list, float time )
	{
		rendering::theme::font_scope themed_font;
		std::unique_lock lock( this->m_mtx );
		const auto& cfg = settings::g_misc.m_impacts;
		const auto& s = xui::ctx( ).style;
		constexpr auto fade_ratio{ 0.8f };
		constexpr auto entry_spacing{ 3.0f };
		constexpr auto base_x{ 15.0f };
		constexpr auto base_y{ 15.0f };
		constexpr auto h{ 24.0f };
		constexpr auto inner_pad{ 1.0f };
		constexpr auto text_pad_x{ 8.0f };
		constexpr auto text_nudge{ 0.0f };
		static const auto miss_accent = xdraw::color{ 255, 100, 100, 255 };
		auto y_offset{ 0.0f };
		for ( auto it = this->m_logs.begin( ); it != this->m_logs.end( ); )
		{
			const auto elapsed = time - it->time;
			const auto duration = it->duration;
			const auto fade_start = duration * fade_ratio;
			if ( elapsed > duration && it->alpha.finished( ) )
			{
				it = this->m_logs.erase( it );
				continue;
			}
			if ( elapsed > fade_start && it->alpha.alpha( ) > 0.5f )
			{
				it->alpha.fade_out( 0.5f );
			}
			it->offset.update( );
			it->alpha.update( );
			if ( !it->snapped && it->offset.settled( ) )
			{
				it->offset.snap( 0.0f );
				it->snapped = true;
			}
			const auto alpha = it->alpha.alpha( );
			const auto slide_x = it->snapped ? 0.0f : it->offset.value( );
			if ( alpha > 0.01f )
			{
				const auto scale_alpha = [ & ]( xdraw::color c ) -> xdraw::color { return c.alpha( static_cast< std::uint8_t >( ( c.a / 255.0f ) * alpha * 255.0f ) ); };
				const auto accent_base = it->is_miss ? miss_accent : s.accent;
				const auto dim_base = tokens::col_text_dim;
				const auto accent_col = scale_alpha( accent_base );
				const auto dim_col = scale_alpha( dim_base );
				struct text_span
				{
					std::string text{};
					bool accent{};
					float w{};
					float h{};
				};
				std::vector<text_span> spans{};
				if ( it->is_miss )
				{
					if ( it->weapon_type == cstypes::weapon_type::knife || it->weapon_type == cstypes::weapon_type::taser )
					{
						const auto weapon_name = it->weapon_type == cstypes::weapon_type::knife ? "knife" : "zeus";
						const auto [a_w, a_h] = xdraw::measure_text( "missed " );
						const auto [b_w, b_h] = xdraw::measure_text( weapon_name );
						const auto [c_w, c_h] = xdraw::measure_text( " on " );
						const auto [d_w, d_h] = xdraw::measure_text( it->name );
						const auto [e_w, e_h] = xdraw::measure_text( " due to " );
						const auto [f_w, f_h] = xdraw::measure_text( "latency" );
						spans.push_back( { "missed ", false, a_w, a_h } );
						spans.push_back( { weapon_name, true, b_w, b_h } );
						spans.push_back( { " on ", false, c_w, c_h } );
						spans.push_back( { it->name, true, d_w, d_h } );
						spans.push_back( { " due to ", false, e_w, e_h } );
						spans.push_back( { "latency", true, f_w, f_h } );
					}
					else
					{
						const auto [a_w, a_h] = xdraw::measure_text( "missed " );
						const auto [b_w, b_h] = xdraw::measure_text( "shot" );
						const auto [c_w, c_h] = xdraw::measure_text( " due to " );
						const auto [d_w, d_h] = xdraw::measure_text( it->reason );
						spans.push_back( { "missed ", false, a_w, a_h } );
						spans.push_back( { "shot", true, b_w, b_h } );
						spans.push_back( { " due to ", false, c_w, c_h } );
						spans.push_back( { it->reason, true, d_w, d_h } );
						if ( !it->hitgroup.empty( ) )
						{
							const auto [e_w, e_h] = xdraw::measure_text( " " );
							const auto [f_w, f_h] = xdraw::measure_text( it->hitgroup );
							spans.push_back( { " ", false, e_w, e_h } );
							spans.push_back( { it->hitgroup, false, f_w, f_h } );
						}
					}
				}
				else
				{
					if ( it->weapon_type == cstypes::weapon_type::knife )
					{
						const auto damage_text = std::to_string( it->damage );
						const auto [a_w, a_h] = xdraw::measure_text( "knifed " );
						const auto [b_w, b_h] = xdraw::measure_text( it->name );
						const auto [c_w, c_h] = xdraw::measure_text( " for " );
						const auto [d_w, d_h] = xdraw::measure_text( damage_text );
						spans.push_back( { "knifed ", false, a_w, a_h } );
						spans.push_back( { it->name, true, b_w, b_h } );
						spans.push_back( { " for ", false, c_w, c_h } );
						spans.push_back( { damage_text, true, d_w, d_h } );
						const auto remaining_text = std::format( " ({} remaining)", it->health );
						const auto [e_w, e_h] = xdraw::measure_text( remaining_text );
						spans.push_back( { remaining_text, false, e_w, e_h } );
					}
					else if ( it->weapon_type == cstypes::weapon_type::taser )
					{
						const auto [a_w, a_h] = xdraw::measure_text( "zapped the fuck out of " );
						const auto [b_w, b_h] = xdraw::measure_text( it->name );
						spans.push_back( { "zapped the fuck out of ", false, a_w, a_h } );
						spans.push_back( { it->name, true, b_w, b_h } );
					}
					else
					{
						const auto damage_text = std::to_string( it->damage );
						const auto [a_w, a_h] = xdraw::measure_text( "hit " );
						const auto [b_w, b_h] = xdraw::measure_text( it->name );
						const auto [c_w, c_h] = xdraw::measure_text( " for " );
						const auto [d_w, d_h] = xdraw::measure_text( damage_text );
						const auto [e_w, e_h] = xdraw::measure_text( " in " );
						const auto [f_w, f_h] = xdraw::measure_text( it->hitgroup );
						spans.push_back( { "hit ", false, a_w, a_h } );
						spans.push_back( { it->name, true, b_w, b_h } );
						spans.push_back( { " for ", false, c_w, c_h } );
						spans.push_back( { damage_text, true, d_w, d_h } );
						spans.push_back( { " in ", false, e_w, e_h } );
						spans.push_back( { it->hitgroup, true, f_w, f_h } );
						if ( !it->reason.empty( ) )
						{
							const auto [g_w, g_h] = xdraw::measure_text( ", " );
							const auto [h_w, h_h] = xdraw::measure_text( it->reason );
							spans.push_back( { ", ", false, g_w, g_h } );
							spans.push_back( { it->reason, false, h_w, h_h } );
						}
					}
				}
				auto text_total_w{ 0.0f };
				auto text_h{ 0.0f };
				for ( const auto& span : spans )
				{
					text_total_w += span.w;
					text_h = std::max( text_h, span.h );
				}
				const auto text_pill_w = text_total_w + text_pad_x * 2.0f;
				const auto total_w = inner_pad + text_pill_w + inner_pad;
				const auto x = base_x + slide_x;
				const auto y = base_y + y_offset;
				{
					rendering::theme::alpha_scope fade( draw_list, alpha );
					rendering::theme::log_background( draw_list, x, y, total_w, h );
				}
				const auto tp_x = x + inner_pad;
				auto tx = tp_x + text_pad_x;
				const auto ty = y + ( h - text_h ) * 0.5f + text_nudge;
				for ( const auto& span : spans )
				{
					draw_list.text( tx, ty, span.text, span.accent ? accent_col : dim_col );
					tx += span.w;
				}
				y_offset += h + entry_spacing;
			}
			++it;
		}
	}
	void impacts::render_hit_effect( xdraw::draw_list& draw_list, float time )
	{
		const auto& cfg = settings::g_misc.m_impacts;
		if ( !cfg.hit_effect.value || this->m_hit_effect_time <= 0.0f )
		{
			return;
		}
		const auto elapsed = time - this->m_hit_effect_time;
		const auto duration = cfg.hit_effect_duration;
		if ( elapsed > duration )
		{
			this->m_hit_effect_time = 0.0f;
			return;
		}
		const auto progress = elapsed / duration;
		const auto fade_in = std::min( elapsed * 15.0f, 1.0f );
		const auto fade_in_smooth = 1.0f - std::pow( 1.0f - fade_in, 3.0f );
		const auto fade_out = 1.0f - std::pow( progress, 0.6f );
		const auto intensity = fade_in_smooth * fade_out * ( cfg.hit_effect_strength / 100.0f );
		const auto [screen_w, screen_h] = xdraw::viewport_size( );
		const auto sw = static_cast< float >( screen_w );
		const auto sh = static_cast< float >( screen_h );
		const auto r = cfg.hit_effect_color.value.r;
		const auto g = cfg.hit_effect_color.value.g;
		const auto b = cfg.hit_effect_color.value.b;
		constexpr auto band_count{ 32 };
		for ( auto i = 0; i < band_count; ++i )
		{
			const auto t = static_cast< float >( i ) / static_cast< float >( band_count - 1 );
			const auto size = 0.01f + t * 0.35f;
			const auto falloff = std::pow( 1.0f - t, 2.5f );
			const auto a = static_cast< std::uint8_t >( std::min( intensity * falloff * 280.0f, 255.0f ) );
			if ( a == 0 )
			{
				continue;
			}
			const auto edge = xdraw::color{ r, g, b, a };
			const auto clear = xdraw::color{ r, g, b, 0 };
			const auto tx = sw * size;
			const auto ty = sh * size;
			draw_list.rect_filled_gradient( 0.0f, 0.0f, tx, sh, edge, clear, clear, edge );
			draw_list.rect_filled_gradient( sw - tx, 0.0f, tx, sh, clear, edge, edge, clear );
			draw_list.rect_filled_gradient( 0.0f, 0.0f, sw, ty, edge, edge, clear, clear );
			draw_list.rect_filled_gradient( 0.0f, sh - ty, sw, ty, clear, clear, edge, edge );
		}
	}
	void impacts::render_bullet_impact_overlays( xdraw::draw_list& draw_list, float time )
	{
		const auto& cfg = settings::g_misc.m_impacts;
		if ( !cfg.bullet_impact_effect.value )
		{
			return;
		}
		const auto type = cfg.bullet_impact_effect_type.value;
		if ( type == settings::misc::impacts::bullet_impact_type::sparks )
		{
			return;
		}
		std::unique_lock lock( this->m_mtx );
		const auto duration = cfg.bullet_impact_effect_duration.value;
		constexpr auto half_size{ 1.75f };
		for ( auto it = this->m_bullet_impacts.begin( ); it != this->m_bullet_impacts.end( ); )
		{
			const auto elapsed = time - it->time;
			if ( elapsed > duration )
			{
				it = this->m_bullet_impacts.erase( it );
				continue;
			}
			const auto progress = elapsed / duration;
			const auto fade = 1.0f - ( progress * progress );
			const auto alpha = static_cast< std::uint8_t >( fade * 255.0f );
			if ( alpha == 0 )
			{
				++it;
				continue;
			}
			const math::vector3 corners[ 8 ]
			{
				it->position + math::vector3{ -half_size, -half_size, -half_size },
				it->position + math::vector3{  half_size, -half_size, -half_size },
				it->position + math::vector3{  half_size,  half_size, -half_size },
				it->position + math::vector3{ -half_size,  half_size, -half_size },
				it->position + math::vector3{ -half_size, -half_size,  half_size },
				it->position + math::vector3{  half_size, -half_size,  half_size },
				it->position + math::vector3{  half_size,  half_size,  half_size },
				it->position + math::vector3{ -half_size,  half_size,  half_size },
			};
			float sx[ 8 ]{}, sy[ 8 ]{};
			auto all_valid{ true };
			for ( auto i = 0; i < 8; ++i )
			{
				const auto proj = systems::g_view.project( corners[ i ] );
				if ( !systems::g_view.projection_valid( proj ) )
				{
					all_valid = false;
					break;
				}
				sx[ i ] = proj.x;
				sy[ i ] = proj.y;
			}
			if ( !all_valid )
			{
				++it;
				continue;
			}
			const auto scale_alpha = [ alpha ]( xdraw::color c ) -> xdraw::color { return xdraw::color{ c.r, c.g, c.b, static_cast< std::uint8_t >( ( c.a / 255.0f ) * ( alpha / 255.0f ) * 255.0f ) }; };
			const auto fill_col = scale_alpha( cfg.bullet_impact_effect_fill_color.value );
			const auto edge_col = scale_alpha( cfg.bullet_impact_effect_edge_color.value );
			constexpr int faces[ 6 ][ 4 ]
			{
				{ 0, 3, 2, 1 },
				{ 4, 5, 6, 7 },
				{ 0, 1, 5, 4 },
				{ 2, 3, 7, 6 },
				{ 0, 4, 7, 3 },
				{ 1, 2, 6, 5 },
			};
			for ( const auto& f : faces )
			{
				float poly[ 8 ]
				{
					sx[ f[ 0 ] ], sy[ f[ 0 ] ],
					sx[ f[ 1 ] ], sy[ f[ 1 ] ],
					sx[ f[ 2 ] ], sy[ f[ 2 ] ],
					sx[ f[ 3 ] ], sy[ f[ 3 ] ],
				};
				draw_list.convex_filled( { poly, 8 }, fill_col );
			}
			constexpr std::pair<int, int> edges[ 12 ]
			{
				{ 0, 1 }, { 1, 2 }, { 2, 3 }, { 3, 0 },
				{ 4, 5 }, { 5, 6 }, { 6, 7 }, { 7, 4 },
				{ 0, 4 }, { 1, 5 }, { 2, 6 }, { 3, 7 },
			};
			if ( cfg.bullet_impact_effect_glow )
			{
				auto& glow = xdraw::get_glow( );
				const auto edge_glow_a = static_cast< std::uint8_t >( static_cast< float >( edge_col.a ) * cfg.bullet_impact_effect_glow_strength );
				const auto edge_glow_col = xdraw::color{ edge_col.r, edge_col.g, edge_col.b, edge_glow_a };
				const auto fill_glow_a = static_cast< std::uint8_t >( static_cast< float >( fill_col.a ) * cfg.bullet_impact_effect_glow_strength );
				const auto fill_glow_col = xdraw::color{ fill_col.r, fill_col.g, fill_col.b, fill_glow_a };
				for ( const auto& f : faces )
				{
					float poly[ 8 ]
					{
						sx[ f[ 0 ] ], sy[ f[ 0 ] ],
						sx[ f[ 1 ] ], sy[ f[ 1 ] ],
						sx[ f[ 2 ] ], sy[ f[ 2 ] ],
						sx[ f[ 3 ] ], sy[ f[ 3 ] ],
					};
					glow.convex_filled( { poly, 8 }, fill_glow_col );
				}
				for ( const auto& [a, b] : edges )
				{
					const float line[ 4 ]{ sx[ a ], sy[ a ], sx[ b ], sy[ b ] };
					glow.polyline( { line, 4 }, edge_glow_col, false, 1.0f );
				}
			}
			for ( const auto& [a, b] : edges )
			{
				const float line[ 4 ]{ sx[ a ], sy[ a ], sx[ b ], sy[ b ] };
				draw_list.polyline( { line, 4 }, edge_col, false, 1.0f );
			}
			++it;
		}
	}
	namespace custom_sound_detail {
		[[nodiscard]] std::wstring sounds_directory( )
		{
			wchar_t app_data[ MAX_PATH ]{};
			if ( FAILED( SHGetFolderPathW( nullptr, CSIDL_APPDATA, nullptr, SHGFP_TYPE_CURRENT, app_data ) ) )
			{
				return {};
			}
			const auto root = std::wstring( app_data ) + L"\\velocity";
			const auto sounds = root + L"\\sounds";
			CreateDirectoryW( root.c_str( ), nullptr );
			CreateDirectoryW( sounds.c_str( ), nullptr );
			return sounds;
		}
		[[nodiscard]] std::string sanitize_filename( std::string_view name )
		{
			std::string out{};
			out.reserve( name.size( ) );
			for ( const auto c : name )
			{
				if ( std::isalnum( static_cast< unsigned char >( c ) ) || c == '_' || c == '-' || c == '.' )
				{
					out.push_back( static_cast< char >( c ) );
				}
			}
			return out;
		}
		[[nodiscard]] bool has_extension( std::string_view name, std::string_view ext )
		{
			if ( name.size( ) < ext.size( ) )
			{
				return false;
			}
			return _strnicmp( name.data( ) + name.size( ) - ext.size( ), ext.data( ), ext.size( ) ) == 0;
		}
void play_engine_path( const char* sound_path, float volume )
		{
			struct
			{
				char padding[ 1080 ];
				int argc;
				const char** argv;
			} args{};
			char volume_str[ 16 ];
			std::snprintf( volume_str, sizeof( volume_str ), "%.2f", volume / 100.0f );
			const char* sound_args[ ]{ "playvol", sound_path, volume_str };
			args.argc = 3;
			args.argv = sound_args;
			memory::call<void>( PATTERN (patterns::play_sound), 0.0f, &args );
		}
		void play_wav_direct( const std::wstring& path, float volume )
		{
			using PlaySoundW_t = BOOL( WINAPI* )( LPCWSTR, HMODULE, DWORD );
			using waveOutSetVolume_t = UINT( WINAPI* )( UINT_PTR, DWORD );
			static const auto winmm = []() -> HMODULE {
				HMODULE mod = GetModuleHandleW( L"winmm.dll" );
				return mod ? mod : LoadLibraryW( L"winmm.dll" );
			}();
			if ( !winmm )
			{
				return;
			}
			static const auto play_fn = reinterpret_cast<PlaySoundW_t>( GetProcAddress( winmm, "PlaySoundW" ) );
			if ( !play_fn )
			{
				return;
			}
			static const auto set_vol_fn = reinterpret_cast<waveOutSetVolume_t>( GetProcAddress( winmm, "waveOutSetVolume" ) );
			if ( set_vol_fn )
			{
				const auto level = static_cast<WORD>( std::clamp( volume / 100.0f, 0.0f, 1.0f ) * 0xFFFFu );
				const DWORD vol = static_cast<DWORD>( level ) | ( static_cast<DWORD>( level ) << 16 );
				set_vol_fn( static_cast<UINT_PTR>( static_cast<UINT>( -1 ) ), vol );
			}
			play_fn( path.c_str( ), nullptr, 0x00020003u );
		}
		[[nodiscard]] std::wstring resolve_sound_path( std::string_view filename )
		{
			const auto sanitized = sanitize_filename( filename );
			if ( sanitized.empty( ) )
			{
				return {};
			}
			const auto directory = sounds_directory( );
			if ( directory.empty( ) )
			{
				return {};
			}
			const auto wide_name = std::wstring( sanitized.begin( ), sanitized.end( ) );
			const auto full_path = directory + L"\\" + wide_name;
			if ( !std::filesystem::exists( full_path ) )
			{
				return {};
			}
			return full_path;
		}
	}
	std::vector<std::string> impacts::list_custom_sounds( )
	{
		std::vector<std::string> files{};
		const auto directory = custom_sound_detail::sounds_directory( );
		if ( directory.empty( ) )
		{
			return files;
		}
		std::error_code ec{};
		for ( const auto& entry : std::filesystem::directory_iterator( directory, ec ) )
		{
			if ( ec || !entry.is_regular_file( ) )
			{
				continue;
			}
			const auto filename = entry.path( ).filename( ).string( );
			if ( filename.empty( ) )
			{
				continue;
			}
			if ( !custom_sound_detail::has_extension( filename, ".wav" ) )
			{
				continue;
			}
			files.push_back( filename );
		}
		std::sort( files.begin( ), files.end( ) );
		return files;
	}
	void impacts::play_custom_sound( std::string_view filename, float volume ) const
	{
		const auto path = custom_sound_detail::resolve_sound_path( filename );
		if ( !path.empty( ) )
		{
			custom_sound_detail::play_wav_direct( path, volume );
		}
	}
	void impacts::play_sound( settings::misc::impacts::sound_type type, float volume, std::string_view custom_file )
	{
		if ( type == settings::misc::impacts::sound_type::custom )
		{
			this->play_custom_sound( custom_file, volume );
			return;
		}
		const char* sound_path{ nullptr };
		switch ( type )
		{
		case settings::misc::impacts::sound_type::shop_click:
			sound_path = "sounds/ui/panorama/mainmenu_press_shop_01";
			break;
		case settings::misc::impacts::sound_type::home_click:
			sound_path = "sounds/ui/panorama/mainmenu_press_home_01";
			break;
		case settings::misc::impacts::sound_type::bell:
			sound_path = "sounds/training/timer_bell";
			break;
		case settings::misc::impacts::sound_type::killcard:
			sound_path = "sounds/ui/killcard_1";
			break;
		case settings::misc::impacts::sound_type::bullet_casing:
			sound_path = "sounds/weapons/fx/tink/bullet_casing_07";
			break;
		case settings::misc::impacts::sound_type::coin_pickup:
			sound_path = "sounds/ui/coin_pickup_01";
			break;
		case settings::misc::impacts::sound_type::item_drop:
			sound_path = "sounds/ui/item_drop";
			break;
		case settings::misc::impacts::sound_type::popcan:
			sound_path = "sounds/physics/metal/metal_popcan_impact_hard3";
			break;
		case settings::misc::impacts::sound_type::key_press:
			sound_path = "sounds/weapons/c4/key_press7";
			break;
		default:
			return;
		}
		custom_sound_detail::play_engine_path( sound_path, volume );
	}
	void impacts::play_hit_effect( std::uintptr_t victim_pawn )
	{
		const auto global_vars = memory::read<std::uintptr_t>( addresses::globals::global_vars );
		const auto current_time = memory::read<float>( global_vars + 0x30 );
		this->m_hit_effect_time = current_time;
	}
	void impacts::play_death_effect( std::uintptr_t victim_pawn )
	{
		const auto particle_manager = memory::read<std::uintptr_t>( addresses::globals::particle_manager );
		if ( !particle_manager )
		{
			return;
		}
		constexpr auto particle_path{ "particles/embedded/fade.vpcf" };
		if ( !this->m_death_effect_loaded )
		{
			struct buffer_string
			{
				std::uint32_t m_unknown1{};
				std::uint32_t m_unknown2{ 0xc00000c8 };
				union
				{
					std::uintptr_t m_str_ptr;
					std::uint8_t data[ 0xc8 ];
				};
				std::uintptr_t m_unknown3{};
				std::uintptr_t m_unknown4{};
			} buffer;
			memory::call<void>(PATTERN (patterns::init_particle_path_buffer), &buffer, particle_path );
			buffer.m_unknown4 = 'fcpv';
			memory::call<void>(PATTERN (patterns::resource_system_precache), addresses::globals::resource_system, &buffer, "" );
			this->m_death_effect_loaded = true;
		}
		auto effect_index{ detail::invalid_particle_effect };
		memory::call<int*>(PATTERN (patterns::particle_create_effect), particle_manager, &effect_index, particle_path, 8, 0ll, 0ll, 0ll, 0 );
		if ( effect_index == detail::invalid_particle_effect )
		{
			return;
		}
		const math::vector3 color{ static_cast< float >( settings::g_misc.m_impacts.death_effect_color.value.r ), static_cast< float >( settings::g_misc.m_impacts.death_effect_color.value.g ), static_cast< float >( settings::g_misc.m_impacts.death_effect_color.value.b ) };
		memory::call<bool>(PATTERN (patterns::particle_set_control_point), particle_manager, effect_index, 2, &color, 0 );
		struct
		{
			std::intptr_t xy{ 0x7f7fffff7f7fffffll };
			int z{ 0x7f7fffff };
		} default_pos;
		memory::call<bool>(PATTERN (patterns::particle_set_entity_binding), particle_manager, effect_index, 0, victim_pawn, 1, nullptr, &default_pos, 1, 0ll );
		memory::call<bool>(PATTERN (patterns::particle_set_entity_binding), particle_manager, effect_index, 1, victim_pawn, 1, nullptr, &default_pos, 1, 0ll );
	}
	void impacts::play_bullet_impact_effect( const math::vector3& position )
	{
		const auto particle_manager = memory::read<std::uintptr_t>( addresses::globals::particle_manager );
		if ( !particle_manager )
		{
			return;
		}
		constexpr auto particle_path{ "particles/embedded/sparks.vpcf" };
		if ( !this->m_bullet_impact_effect_loaded )
		{
			struct buffer_string
			{
				std::uint32_t m_unknown1{};
				std::uint32_t m_unknown2{ 0xc00000c8 };
				union
				{
					std::uintptr_t m_str_ptr;
					std::uint8_t data[ 0xc8 ];
				};
				std::uintptr_t m_unknown3{};
				std::uintptr_t m_unknown4{};
			} buffer;
			memory::call<void>(PATTERN (patterns::init_particle_path_buffer), &buffer, particle_path );
			buffer.m_unknown4 = 'fcpv';
			memory::call<void>(PATTERN (patterns::resource_system_precache), addresses::globals::resource_system, &buffer, "" );
			this->m_bullet_impact_effect_loaded = true;
		}
		auto effect_index{ detail::invalid_particle_effect };
		memory::call<int*>(PATTERN (patterns::particle_create_effect), particle_manager, &effect_index, particle_path, 8, 0ll, 0ll, 0ll, 0 );
		if ( effect_index == detail::invalid_particle_effect )
		{
			return;
		}
		const auto& cfg = settings::g_misc.m_impacts;
		memory::call<bool>(PATTERN (patterns::particle_set_control_point), particle_manager, effect_index, 0, &position, 0 );
		const math::vector3 color{ static_cast< float >( cfg.bullet_impact_effect_color_spark.value.r ), static_cast< float >( cfg.bullet_impact_effect_color_spark.value.g ), static_cast< float >( cfg.bullet_impact_effect_color_spark.value.b ) };
		memory::call<bool>(PATTERN (patterns::particle_set_control_point), particle_manager, effect_index, 1, &color, 0 );
	}
	void impacts::play_bullet_tracer( const math::vector3& position )
	{
		const auto particle_manager = memory::read<std::uintptr_t>( addresses::globals::particle_manager );
		if ( !particle_manager || !systems::g_local.get( ).is_alive )
		{
			return;
		}
		constexpr auto particle_path{ "particles/embedded/tracer.vpcf" };
		if ( !this->m_bullet_tracers_loaded )
		{
			struct buffer_string
			{
				std::uint32_t m_unknown1{};
				std::uint32_t m_unknown2{ 0xc00000c8 };
				union
				{
					std::uintptr_t m_str_ptr;
					std::uint8_t data[ 0xc8 ];
				};
				std::uintptr_t m_unknown3{};
				std::uintptr_t m_unknown4{};
			} buffer;
			memory::call<void>(PATTERN (patterns::init_particle_path_buffer), &buffer, particle_path );
			buffer.m_unknown4 = 'fcpv';
			memory::call<void>(PATTERN (patterns::resource_system_precache), addresses::globals::resource_system, &buffer, "" );
			this->m_bullet_tracers_loaded = true;
		}
		auto effect_index{ detail::invalid_particle_effect };
		memory::call<int*>(PATTERN (patterns::particle_create_effect), particle_manager, &effect_index, particle_path, 8, 0ll, 0ll, 0ll, 0 );
		if ( effect_index == detail::invalid_particle_effect )
		{
			return;
		}
		const auto& cfg = settings::g_misc.m_impacts;
		memory::call<bool>( PATTERN (patterns::particle_set_control_point), particle_manager, effect_index, 0, &this->m_buffered_eye_position, 0 );
		memory::call<bool>( PATTERN (patterns::particle_set_control_point), particle_manager, effect_index, 1, &position, 0 );
		const math::vector3 color{ static_cast< float >( cfg.bullet_tracer_color.value.r ), static_cast< float >( cfg.bullet_tracer_color.value.g ), static_cast< float >( cfg.bullet_tracer_color.value.b ) };
		memory::call<bool>( PATTERN (patterns::particle_set_control_point), particle_manager, effect_index, 2, &color, 0 );
		const math::vector3 lifetime{ cfg.bullet_tracer_duration, 0.0f, 0.0f };
		memory::call<bool>( PATTERN (patterns::particle_set_control_point), particle_manager, effect_index, 3, &lifetime, 0 );
	}
	void impacts::flush_buffered_impacts( )
	{
		if ( this->m_buffered_impacts.empty( ) )
		{
			return;
		}
		const auto& cfg = settings::g_misc.m_impacts;
		const auto& final_pos = this->m_buffered_impacts.back( );
		const auto ray = final_pos - this->m_buffered_eye_position;
		const auto ray_len = ray.length( );
		if ( ray_len < 0.1f )
		{
			return;
		}
		const auto ray_dir = ray * ( 1.0f / ray_len );
		for ( const auto& impact : this->m_buffered_impacts )
		{
			const auto to_impact = impact - this->m_buffered_eye_position;
			const auto proj = to_impact.dot( ray_dir );
			const auto corrected = this->m_buffered_eye_position + ray_dir * std::max( proj, 0.0f );
			const auto type = cfg.bullet_impact_effect_type.value;
			const auto show_overlay = type == settings::misc::impacts::bullet_impact_type::overlay || type == settings::misc::impacts::bullet_impact_type::both;
			if ( cfg.bullet_impact_effect.value && show_overlay )
			{
				this->m_bullet_impacts.push_back( { corrected,  this->m_buffered_impact_time } );
				if ( this->m_bullet_impacts.size( ) > 64 )
				{
					this->m_bullet_impacts.erase( this->m_bullet_impacts.begin( ) );
				}
			}
		}
		if ( cfg.bullet_tracers.value )
		{
			this->play_bullet_tracer( final_pos );
		}
	}
}
