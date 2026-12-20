#pragma once
#include <algorithm>
#include <cmath>
#include <utilities/proto/proto.hpp>

namespace subtick_steps {
	inline constexpr int maximum{ 32 };
	inline void remove_analog( proto::base_usercmd_pb* base ) {
		if (!base) return;
		const auto steps = base->mutable_subtick_moves();
		if (!steps->m_rep) return;
		int kept{};
		for (int i = 0; i < steps->size(); ++i) {
			const auto step = steps->mutable_at(i);
			if (step && step->button()) std::swap(steps->m_rep->elements[kept++], steps->m_rep->elements[i]);
			else if (step) *step = {};
		}
		steps->m_current_size = kept;
	}
	// Rebuild movement on each edit, retaining shot events and their timing.
	// Jump/movement events are regenerated from the current command's buttons;
	// retaining our previous jump release/press would accumulate those as well.
	inline void reset_movement( proto::base_usercmd_pb* base ) {
		if ( !base ) return;
		const auto steps = base->mutable_subtick_moves( );
		if ( !steps->m_rep ) { steps->clear( ); return; }
		const auto count = steps->size( );
		int kept{};
		for ( int i = 0; i < count; ++i ) {
			const auto step = steps->mutable_at( i );
			if ( !step ) continue;
			constexpr auto attacks = ( 1ull << 0 ) | ( 1ull << 11 );
			if ( step->m_has_bits.test( 0x1u ) && ( step->button( ) & attacks ) ) {
				std::swap( steps->m_rep->elements[kept++], steps->m_rep->elements[i] );
			} else *step = {};
		}
		steps->m_current_size = kept;
	}
	inline void sort( proto::base_usercmd_pb* base ) {
		const auto steps = base->mutable_subtick_moves( );
		if ( !steps->m_rep ) return;
		// Small lists are already mostly ordered. Insertion sort is stable and
		// avoids stable_sort's temporary allocation on every command edit.
		for ( int i = 1; i < steps->size( ); ++i ) {
			const auto value = steps->m_rep->elements[i];
			const auto when = proto::impl_ptr<proto::subtick_move_step>( value )->when( );
			auto j = i;
			while ( j > 0 && proto::impl_ptr<proto::subtick_move_step>( steps->m_rep->elements[j - 1] )->when( ) > when ) {
				steps->m_rep->elements[j] = steps->m_rep->elements[j - 1]; --j;
			}
			steps->m_rep->elements[j] = value;
		}
	}
	// Reverie's reservation rule merges analog samples away from a landing boundary.
	// Button events and the cumulative analog/yaw/pitch movement remain intact.
	inline bool reserve( proto::base_usercmd_pb* base, int count, float when ) {
		if ( !base || count < 0 || count > 32 ) return false;
		const auto steps = base->mutable_subtick_moves( );
		if ( steps->size( ) + count <= 32 ) return true;
		if ( !steps->m_rep ) return false;
		auto elements = steps->m_rep->elements;
		float before{}, after{ 1.0f };
		for ( int i = 0; i < steps->size( ); ++i ) {
			const auto fraction = std::nearbyint( steps->mutable_at( i )->when( ) * 64.0f ) / 64.0f;
			if ( fraction < when ) before = (std::max)( before, fraction );
			else after = (std::min)( after, fraction );
		}
		auto can_merge = [&]( int i ) {
			if ( steps->mutable_at( i )->button( ) || steps->mutable_at( i + 1 )->button( ) ) return false;
			const auto fraction = std::nearbyint( steps->mutable_at( i )->when( ) * 64.0f ) / 64.0f;
			return fraction > 0.0f && ( fraction < before || fraction > after );
		};
		int available = 32 - steps->size( );
		for ( int i = 1; i + 1 < steps->size( ); ++i ) if ( can_merge( i ) ) ++available;
		if ( available < count ) return false;
		while ( steps->size( ) + count > 32 ) {
			int index = -1;
			for ( int i = 1; i + 1 < steps->size( ); ++i )
				if ( can_merge( i ) && ( index < 0 || steps->mutable_at( i )->when( ) > after ) ) index = i;
			if ( index < 0 ) return false;
			const auto step = steps->mutable_at( index ), next = steps->mutable_at( index + 1 );
			next->set_analog_forward_delta( next->m_analog_forward_delta + step->m_analog_forward_delta );
			next->set_analog_left_delta( next->m_analog_left_delta + step->m_analog_left_delta );
			next->set_pitch_delta( next->m_pitch_delta + step->m_pitch_delta );
			next->set_yaw_delta( next->m_yaw_delta + step->m_yaw_delta );
			const auto reusable = elements[index];
			for ( int i = index; i + 1 < steps->size( ); ++i ) elements[i] = elements[i + 1];
			elements[--steps->m_current_size] = reusable;
		}
		return true;
	}
}
