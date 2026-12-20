#include <core/resources/fonts/pixel7.hpp>
#include <core/resources/fonts/inter.hpp>
#include <core/resources/fonts/museo.hpp>
#include "../rendering.hpp"
namespace rendering {
	void fonts::initialize( )
	{
		this->inter_bold = xdraw::load_font( std::as_bytes( std::span{ resources::fonts::inter::bold } ), 16.0f );
		this->menu = xdraw::load_font( std::as_bytes( std::span{ resources::fonts::museo::bold } ), 13.0f );
		this->smallest_pixel7 = xdraw::load_font( std::as_bytes( std::span{ resources::fonts::pixel7::smallest } ), 10.5f );
	}
}
